//! Only the single-use ticket goes to the launcher. The proof lives for one service run.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

use akash_kernel::{Kernel, Result, SharedKernel};
use akash_proto::WindowProof;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use subtle::ConstantTimeEq;

/// How long the launcher's file keeps one ticket.
const SHOWN: Duration = Duration::from_secs(60);
/// A ticket read just before it is replaced still has to survive a slow browser start.
const LIFETIME: Duration = Duration::from_secs(120);

fn secret(kernel: &dyn Kernel) -> Result<String> {
    let mut bytes = [0; 32];
    kernel.fill_random(&mut bytes)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

struct Ticket {
    value: String,
    expires: Duration,
}

impl Ticket {
    fn issue(kernel: &dyn Kernel) -> Result<Self> {
        let value = secret(kernel)?;
        kernel.set_window_ticket(Some(&value))?;
        Ok(Self {
            value,
            expires: Duration::from_micros(kernel.uptime_us()) + LIFETIME,
        })
    }

    fn remaining(&self, kernel: &dyn Kernel) -> Duration {
        self.expires
            .saturating_sub(Duration::from_micros(kernel.uptime_us()))
    }

    fn admits(&self, ticket: &str, kernel: &dyn Kernel) -> bool {
        bool::from(self.value.as_bytes().ct_eq(ticket.as_bytes()))
            && !self.remaining(kernel).is_zero()
    }
}

struct Tickets {
    /// In the launcher's file.
    shown: Ticket,
    /// The one before, if nobody used it.
    last: Option<Ticket>,
}

pub(crate) struct Window {
    kernel: SharedKernel,
    tickets: Mutex<Tickets>,
    proof: String,
}

impl Window {
    pub fn open(kernel: SharedKernel) -> Result<Arc<Self>> {
        let window = Arc::new(Self {
            proof: secret(&*kernel)?,
            tickets: Mutex::new(Tickets {
                shown: Ticket::issue(&*kernel)?,
                last: None,
            }),
            kernel,
        });
        tokio::spawn(Self::renew(Arc::downgrade(&window)));
        Ok(window)
    }

    pub fn admits(&self, proof: &str) -> bool {
        self.proof.as_bytes().ct_eq(proof.as_bytes()).into()
    }

    pub fn enter(&self, ticket: &str) -> Result<Option<WindowProof>> {
        let mut tickets = self.current()?;
        if tickets.shown.admits(ticket, &*self.kernel) {
            // Don't release the lock or issue the proof until the replacement is in place.
            tickets.shown = Ticket::issue(&*self.kernel)?;
        } else if tickets
            .last
            .take_if(|last| last.admits(ticket, &*self.kernel))
            .is_none()
        {
            return Ok(None);
        }
        Ok(Some(WindowProof {
            proof: self.proof.clone(),
        }))
    }

    // The timer keeps the file fresh for the next launch. Check the time under the same
    // lock on every exchange, even if the timer hasn't run yet.
    fn current(&self) -> Result<MutexGuard<'_, Tickets>> {
        let mut tickets = self.tickets.lock().unwrap_or_else(PoisonError::into_inner);
        if self.shown_for(&tickets).is_zero() {
            let next = Ticket::issue(&*self.kernel)?;
            tickets.last = Some(std::mem::replace(&mut tickets.shown, next));
        }
        Ok(tickets)
    }

    /// How much longer the file keeps its ticket.
    fn shown_for(&self, tickets: &Tickets) -> Duration {
        tickets
            .shown
            .remaining(&*self.kernel)
            .saturating_sub(LIFETIME - SHOWN)
    }

    async fn renew(window: Weak<Self>) {
        let mut delay = SHOWN;
        loop {
            tokio::time::sleep(delay).await;
            let Some(active) = window.upgrade() else {
                return;
            };
            let next = tokio::task::spawn_blocking(move || {
                active.current().map(|tickets| active.shown_for(&tickets))
            })
            .await;
            delay = match next {
                Ok(Ok(remaining)) => remaining,
                _ => {
                    tracing::error!("could not renew the window ticket");
                    Duration::from_secs(1)
                }
            };
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        if self.kernel.set_window_ticket(None).is_err() {
            tracing::warn!("could not remove the window ticket");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akash_kernel::MemoryKernel;

    /// As if this much time had gone by, without the timer noticing.
    fn wait(window: &Window, time: Duration) {
        let mut tickets = window.tickets.lock().unwrap();
        tickets.shown.expires -= time;
        if let Some(last) = &mut tickets.last {
            last.expires -= time;
        }
    }

    #[tokio::test]
    async fn a_ticket_read_just_before_it_is_replaced_still_opens_a_window_once() {
        let kernel = Arc::new(MemoryKernel::new(0).unwrap());
        let window = Window::open(kernel.clone()).unwrap();
        let read = kernel.window_ticket().unwrap();
        wait(&window, SHOWN + Duration::from_secs(30));
        assert!(window.enter(&read).unwrap().is_some());
        assert!(window.enter(&read).unwrap().is_none());
        let shown = kernel.window_ticket().unwrap();
        assert!(read != shown);
        assert!(window.enter(&shown).unwrap().is_some());
    }

    #[tokio::test]
    async fn an_old_ticket_opens_nothing_even_if_the_timer_has_not_run() {
        let kernel = Arc::new(MemoryKernel::new(0).unwrap());
        let window = Window::open(kernel.clone()).unwrap();
        let old = kernel.window_ticket().unwrap();
        wait(&window, LIFETIME);
        assert!(window.enter(&old).unwrap().is_none());
        assert!(
            window
                .enter(&kernel.window_ticket().unwrap())
                .unwrap()
                .is_some()
        );
    }
}
