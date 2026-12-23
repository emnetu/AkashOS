//! One PTY and one VT parser per session. HTTP readers see only the latest
//! published frame, so a slow or absent reader cannot block the shell.

mod filter;
mod screen;

use std::{
    collections::HashMap,
    io,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use akash_kernel::{TERMINAL_INPUT_TIMEOUT, Terminal};
use akash_proto::{
    MachineOwner, ProjectId, SessionId, TerminalClose, TerminalCursor, TerminalEvent,
    TerminalInput, TerminalOpen, TerminalOutput, TerminalResize, TerminalSession, TerminalSize,
};
use tokio::{
    sync::{OwnedRwLockWriteGuard, OwnedSemaphorePermit, RwLock, Semaphore, mpsc, oneshot, watch},
    time::{MissedTickBehavior, interval, timeout},
};

use crate::{Error, Result, Workspace, random_id};
use screen::{Display, Frame};

const IO_TIMEOUT: Duration = Duration::from_secs(3);
const FRAME_TIME: Duration = Duration::from_millis(16);

pub(super) struct Sessions {
    active: Arc<Mutex<Vec<Session>>>,
    slots: Arc<Semaphore>,
    listeners: Arc<Semaphore>,
    /// An open terminal holds the one of its project for reading.
    projects: Mutex<HashMap<ProjectId, Arc<RwLock<()>>>>,
}

struct Session {
    id: SessionId,
    actions: mpsc::Sender<Action>,
    tail: watch::Receiver<Tail>,
    // Closing a session or dropping the service releases the lease, even
    // when the PTY is waiting indefinitely for the next byte.
    lifetime: oneshot::Sender<()>,
}

struct Action {
    change: Change,
    reply: oneshot::Sender<Result<()>>,
}

enum Change {
    Input(String),
    Size(TerminalSize),
}

fn check_size(size: TerminalSize) -> Result<()> {
    if !(1..=512).contains(&size.cols) || !(1..=512).contains(&size.rows) {
        return Err(Error::Size);
    }
    Ok(())
}

impl Workspace {
    pub async fn open(&self, request: TerminalOpen) -> Result<TerminalSession> {
        let grant = self.project(&request.project_id)?;
        let size = request.size;
        let session = TerminalSession {
            project_id: request.project_id,
            session_id: SessionId(random_id(self.kernel.as_ref())?),
            size,
        };
        let owner = MachineOwner::Terminal {
            session_id: session.session_id.clone(),
        };
        let connect = async {
            let mut pty = grant.terminal(size.cols, size.rows).await?;
            if !pty.report_usage(&self.kernel.workloads(), owner) {
                tracing::warn!("workspace usage is unavailable for a terminal");
            }
            Ok(pty)
        };
        self.terminals.start(session, connect).await
    }

    pub async fn input(&self, request: TerminalInput) -> Result<()> {
        self.terminals
            .change(request.session_id, Change::Input(request.input))
            .await
    }

    pub async fn resize(&self, request: TerminalResize) -> Result<()> {
        self.terminals
            .change(request.session_id, Change::Size(request.size))
            .await
    }

    pub async fn close(&self, request: TerminalClose) -> Result<()> {
        let mut session = {
            let mut active = self.terminals.active();
            let index = active
                .iter()
                .position(|s| s.id == request.session_id)
                .ok_or(Error::Ended)?;
            active.remove(index)
        };
        drop(session.lifetime);
        session
            .tail
            .wait_for(Tail::ended)
            .await
            .map_err(|_| Error::Terminal)?;
        Ok(())
    }

    pub fn listen(&self, request: TerminalCursor) -> Result<Listener> {
        let tail = self
            .terminals
            .active()
            .iter()
            .find(|s| s.id == request.session_id)
            .ok_or(Error::Ended)?
            .tail
            .clone();
        let slot = self
            .terminals
            .listeners
            .clone()
            .try_acquire_owned()
            .map_err(|_| Error::Busy)?;
        Ok(Listener {
            tail,
            after: request.after,
            _slot: slot,
        })
    }
}

impl Sessions {
    pub(super) fn new() -> Self {
        Self {
            active: Arc::default(),
            slots: Arc::new(Semaphore::new(16)),
            listeners: Arc::new(Semaphore::new(32)),
            projects: Mutex::default(),
        }
    }

    fn project(&self, id: &ProjectId) -> Arc<RwLock<()>> {
        let mut projects = self.projects.lock().unwrap_or_else(PoisonError::into_inner);
        projects.entry(id.clone()).or_default().clone()
    }

    /// Keeps terminals out of a project for as long as the answer lives. Otherwise it is how
    /// many are open.
    pub(super) fn pause(
        &self,
        id: &ProjectId,
    ) -> std::result::Result<OwnedRwLockWriteGuard<()>, usize> {
        self.project(id).try_write_owned().map_err(|_| {
            let active = self.active();
            let open = active
                .iter()
                .filter(|s| s.tail.borrow().info.project_id == *id);
            // One that is just opening isn't there yet.
            open.count().max(1)
        })
    }

    fn active(&self) -> MutexGuard<'_, Vec<Session>> {
        self.active.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn catalog(&self) -> Vec<TerminalSession> {
        self.active()
            .iter()
            .map(|s| s.tail.borrow().info.clone())
            .collect()
    }

    async fn start(
        &self,
        info: TerminalSession,
        connect: impl Future<Output = io::Result<Box<dyn Terminal>>>,
    ) -> Result<TerminalSession> {
        check_size(info.size)?;
        let slot = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| Error::Busy)?;
        let project = self.project(&info.project_id);
        let project = project.try_read_owned().map_err(|_| Error::Busy)?;
        let pty = match timeout(IO_TIMEOUT, connect).await {
            Ok(Ok(pty)) => pty,
            Ok(Err(error)) if error.kind() == io::ErrorKind::Unsupported => {
                return Err(Error::Terminal);
            }
            Ok(Err(_)) | Err(_) => return Err(Error::TerminalBlocked),
        };
        let id = info.session_id.clone();
        let mut display = Display::new(info.size);
        let (output, tail) = watch::channel(Tail {
            info: info.clone(),
            frame: Arc::new(display.capture(None)),
            ended: false,
        });
        let (actions, incoming) = mpsc::channel(8);
        let (lifetime, stop) = oneshot::channel();
        {
            let mut active = self.active();
            if active.iter().any(|s| s.id == id) {
                return Err(Error::Id);
            }
            active.push(Session {
                id: id.clone(),
                actions,
                tail,
                lifetime,
            });
        }
        let registry = Arc::downgrade(&self.active);
        tokio::spawn(async move {
            tokio::select! {
                biased;
                _ = stop => {}
                _ = pump(pty.as_ref(), &output, incoming, &mut display) => {}
            }
            drop(pty);
            if let Some(active) = registry.upgrade() {
                active
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .retain(|s| s.id != id);
            }
            drop((slot, project));
            publish(&output, &mut display);
            output.send_modify(|tail| tail.ended = true);
        });
        Ok(info)
    }

    async fn change(&self, id: SessionId, change: Change) -> Result<()> {
        let (reply, result) = oneshot::channel();
        {
            let active = self.active();
            let session = active.iter().find(|s| s.id == id).ok_or(Error::Ended)?;
            match &change {
                Change::Input(input) if input.is_empty() || input.len() > 8192 => {
                    return Err(Error::Input);
                }
                Change::Input(_) => {}
                Change::Size(size) => check_size(*size)?,
            }
            session
                .actions
                .try_send(Action { change, reply })
                .map_err(|e| match e {
                    mpsc::error::TrySendError::Full(_) => Error::Busy,
                    mpsc::error::TrySendError::Closed(_) => Error::Ended,
                })?;
        }
        result.await.map_err(|_| Error::Ended)?
    }
}

async fn write(pty: &dyn Terminal, bytes: &[u8]) -> Result<()> {
    let total = bytes.len();
    // Leave time for the worker's final byte count after its write deadline.
    let kind = match timeout(TERMINAL_INPUT_TIMEOUT + IO_TIMEOUT, pty.write(bytes)).await {
        Ok(Ok(written)) if written == total => return Ok(()),
        Ok(Ok(written)) if written < total => return Err(Error::PartialInput { written, total }),
        Ok(Ok(_)) => io::ErrorKind::InvalidData,
        Ok(Err(error)) => error.kind(),
        Err(_) => io::ErrorKind::TimedOut,
    };
    tracing::warn!(?kind, "terminal input was not acknowledged");
    Err(Error::UnconfirmedInput)
}

fn publish(output: &watch::Sender<Tail>, display: &mut Display) {
    let old = output.borrow().frame.clone();
    let frame = display.capture(Some(&old));
    if frame.seq != old.seq {
        output.send_modify(|tail| {
            tail.info.size = frame.size;
            tail.frame = Arc::new(frame);
        });
    }
}

async fn pump(
    pty: &dyn Terminal,
    output: &watch::Sender<Tail>,
    mut incoming: mpsc::Receiver<Action>,
    display: &mut Display,
) {
    let mut buffer = [0; 8192];
    let mut frames = interval(FRAME_TIME);
    frames.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut dirty = false;
    let mut held = 0;
    // User input and query answers must not interleave, even on a short
    // write. Neither is allowed to stop the PTY reader.
    let mut sending: Option<Pin<Box<dyn Future<Output = ()> + Send + '_>>> = None;
    loop {
        tokio::select! {
            _ = frames.tick(), if dirty => {
                // An interrupted synchronized update must not hide the shell.
                if display.synchronized() && held < 8 {
                    held += 1;
                } else {
                    publish(output, display);
                    held = 0;
                    dirty = false;
                }
            }
            _ = async { sending.as_mut().unwrap().await }, if sending.is_some() => sending = None,
            action = incoming.recv(), if sending.is_none() => {
                let Some(Action { change, reply }) = action else { return };
                if reply.is_closed() {
                    continue;
                }
                match change {
                    Change::Size(size) => {
                        let result = timeout(IO_TIMEOUT, pty.resize(size.cols, size.rows)).await;
                        let result = if let Ok(Ok(())) = result {
                            display.resize(size);
                            publish(output, display);
                            dirty = false;
                            held = 0;
                            Ok(())
                        } else {
                            Err(Error::Terminal)
                        };
                        let _ = reply.send(result);
                    }
                    Change::Input(input) => {
                        sending = Some(Box::pin(async move {
                            let _ = reply.send(write(pty, input.as_bytes()).await);
                        }));
                    }
                }
            }
            result = pty.read(&mut buffer) => {
                let count = match result {
                    Ok(0) => return,
                    Ok(n) => n,
                    Err(error) => {
                        tracing::warn!(kind = ?error.kind(), "a terminal stopped sending output");
                        return;
                    }
                };
                display.process(&buffer[..count]);
                dirty = true;
                tokio::task::yield_now().await;
            }
        }
        if sending.is_none() {
            let replies = display.replies();
            if !replies.is_empty() {
                sending = Some(Box::pin(async move {
                    if let Err(error) = write(pty, &replies).await {
                        tracing::warn!(%error, "a terminal query went unanswered");
                    }
                }));
            }
        }
    }
}

#[derive(Clone)]
struct Tail {
    info: TerminalSession,
    frame: Arc<Frame>,
    ended: bool,
}

impl Tail {
    fn ended(&self) -> bool {
        self.ended
    }

    fn next(&self, after: u64) -> Option<TerminalEvent> {
        let seq = self.frame.seq;
        if self.ended && after == seq + 1 {
            return None;
        }
        if after == seq {
            return self.ended.then_some(TerminalEvent {
                seq: seq + 1,
                event: TerminalOutput::Ended,
            });
        }
        Some(TerminalEvent {
            seq,
            event: TerminalOutput::Screen(self.frame.after(after)),
        })
    }
}

pub struct Listener {
    tail: watch::Receiver<Tail>,
    after: u64,
    _slot: OwnedSemaphorePermit,
}

impl Listener {
    pub async fn next_event(&mut self) -> Option<TerminalEvent> {
        loop {
            let tail = self.tail.borrow_and_update().clone();
            if let Some(event) = tail.next(self.after) {
                self.after = event.seq;
                return Some(event);
            }
            self.tail.changed().await.ok()?;
        }
    }
}

#[cfg(test)]
mod tests;
