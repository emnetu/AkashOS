//! Only the single-use ticket goes to the launcher. The proof lives for one service run.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

use akash_kernel::{Kernel, Result, SharedKernel};
use akash_proto::WindowProof;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use subtle::ConstantTimeEq;

const LIFETIME: Duration = Duration::from_secs(60);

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
}

pub(crate) struct Window {
    kernel: SharedKernel,
    ticket: Mutex<Ticket>,
    proof: String,
}

impl Window {
    pub fn open(kernel: SharedKernel) -> Result<Arc<Self>> {
        let window = Arc::new(Self {
            proof: secret(&*kernel)?,
            ticket: Mutex::new(Ticket::issue(&*kernel)?),
            kernel,
        });
        tokio::spawn(Self::renew(Arc::downgrade(&window)));
        Ok(window)
    }

    pub fn admits(&self, proof: &str) -> bool {
        self.proof.as_bytes().ct_eq(proof.as_bytes()).into()
    }

    pub fn enter(&self, ticket: &str) -> Result<Option<WindowProof>> {
        let mut current = self.current()?;
        if !bool::from(current.value.as_bytes().ct_eq(ticket.as_bytes())) {
            return Ok(None);
        }
        // Don't release the lock or issue the proof until the replacement is in place.
        *current = Ticket::issue(&*self.kernel)?;
        Ok(Some(WindowProof {
            proof: self.proof.clone(),
        }))
    }

    // The timer keeps the file fresh for the next launch. Check the deadline under
    // the same lock on every exchange, even if the timer hasn't run yet.
    fn current(&self) -> Result<MutexGuard<'_, Ticket>> {
        let mut current = self.ticket.lock().unwrap_or_else(PoisonError::into_inner);
        if current.remaining(&*self.kernel).is_zero() {
            *current = Ticket::issue(&*self.kernel)?;
        }
        Ok(current)
    }

    async fn renew(window: Weak<Self>) {
        let mut delay = LIFETIME;
        loop {
            tokio::time::sleep(delay).await;
            let Some(active) = window.upgrade() else {
                return;
            };
            let next = tokio::task::spawn_blocking(move || {
                active
                    .current()
                    .map(|ticket| ticket.remaining(&*active.kernel))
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

    #[tokio::test]
    async fn a_minute_old_ticket_is_replaced_even_if_the_timer_has_not_run() {
        let kernel = Arc::new(MemoryKernel::new(0).unwrap());
        let window = Window::open(kernel.clone()).unwrap();
        let old = kernel.window_ticket().unwrap();
        window.ticket.lock().unwrap().expires -= Duration::from_secs(60);
        assert!(window.enter(&old).unwrap().is_none());
        let fresh = kernel.window_ticket().unwrap();
        assert!(old != fresh);
        assert!(window.enter(&fresh).unwrap().is_some());
    }
}
