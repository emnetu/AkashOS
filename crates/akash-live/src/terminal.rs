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

use akash_kernel::{Project, TERMINAL_INPUT_TIMEOUT, Terminal};
use akash_proto::{
    MachineOwner, ProjectId, SessionId, TerminalClose, TerminalCursor, TerminalEvent,
    TerminalInput, TerminalOpen, TerminalOutput, TerminalResize, TerminalSession, TerminalSize,
};
use tokio::{
    sync::{
        OwnedRwLockReadGuard, OwnedRwLockWriteGuard, OwnedSemaphorePermit, RwLock, Semaphore, mpsc,
        oneshot, watch,
    },
    time::{Instant, sleep_until, timeout},
};

use crate::{Error, Result, Workspace, checkpoints::Keeper, random_id};
use screen::{Display, Frame};

const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
const IO_TIMEOUT: Duration = Duration::from_secs(3);
const FRAME_TIME: Duration = Duration::from_millis(34);
const BYTES_PER_FRAME: usize = 512 * 1024;
/// How often a project is saved while a terminal of it is used.
const SAVE_EVERY: Duration = Duration::from_secs(10 * 60);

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

/// Room for one more terminal. While this exists, its project doesn't go back.
struct Place {
    _slot: OwnedSemaphorePermit,
    _project: OwnedRwLockReadGuard<()>,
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
        let project = self.project(&request.project_id)?;
        // Nobody should wait for a save first and only then hear this.
        if !project.has_terminal() {
            return Err(Error::Terminal);
        }
        let size = request.size;
        let session = SessionId(random_id(self.kernel.as_ref())?);
        let owner = MachineOwner::Terminal {
            session_id: session.clone(),
        };
        let connect = async {
            let mut pty = project.terminal(size.cols, size.rows).await?;
            if !pty.report_usage(&self.kernel.workloads(), owner) {
                tracing::warn!("workspace usage is unavailable for a terminal");
            }
            Ok(pty)
        };
        self.open_with(request, session, connect).await
    }

    /// What happens in a terminal is only undone by going back to a checkpoint. So there is
    /// one before the first terminal of a project opens, and more while it is used.
    async fn open_with(
        &self,
        request: TerminalOpen,
        session_id: SessionId,
        connect: impl Future<Output = io::Result<Box<dyn Terminal>>>,
    ) -> Result<TerminalSession> {
        let project = self.project(&request.project_id)?.clone();
        let place = self.terminals.place(&request.project_id, request.size)?;
        if !request.without_checkpoint && self.terminals.open_in(&request.project_id) == 0 {
            let saved = self
                .keeper
                .save(project.clone(), "Before a terminal opened");
            saved.await.map_err(|why| Error::NoWayBack(why.into()))?;
        }
        let info = TerminalSession {
            project_id: request.project_id,
            session_id,
            size: request.size,
        };
        let tail = self.terminals.start(info.clone(), place, connect).await?;
        let at_once = request.without_checkpoint;
        tokio::spawn(keep_saving(self.keeper.clone(), project, tail, at_once));
        Ok(info)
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
        let project = self.project(id).try_write_owned();
        // One that is just opening isn't among the open ones yet.
        project.map_err(|_| self.open_in(id).max(1))
    }

    fn open_in(&self, id: &ProjectId) -> usize {
        let of_project = |s: &&Session| s.tail.borrow().info.project_id == *id;
        self.active().iter().filter(of_project).count()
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

    fn place(&self, project: &ProjectId, size: TerminalSize) -> Result<Place> {
        check_size(size)?;
        let slot = self.slots.clone().try_acquire_owned();
        let project = self.project(project).try_read_owned();
        Ok(Place {
            _slot: slot.map_err(|_| Error::Busy)?,
            _project: project.map_err(|_| Error::Busy)?,
        })
    }

    async fn start(
        &self,
        info: TerminalSession,
        place: Place,
        connect: impl Future<Output = io::Result<Box<dyn Terminal>>>,
    ) -> Result<watch::Receiver<Tail>> {
        let pty = match timeout(OPEN_TIMEOUT, connect).await {
            Ok(Ok(pty)) => pty,
            Ok(Err(error)) if error.kind() == io::ErrorKind::Unsupported => {
                return Err(Error::Terminal);
            }
            Ok(Err(_)) | Err(_) => return Err(Error::TerminalBlocked),
        };
        let id = info.session_id.clone();
        let mut display = Display::new(info.size);
        let (output, tail) = watch::channel(Tail {
            info,
            frame: Arc::new(display.capture(None)),
            ended: false,
        });
        let opened = tail.clone();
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
            drop(place);
            publish(&output, &mut display);
            output.send_modify(|tail| tail.ended = true);
        });
        Ok(opened)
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

/// Saves a project while one of its terminals is used, and once more when that one is closed.
/// It starts at once if nobody waited for a save. A failed one is told by the [`Keeper`] and
/// tried again.
async fn keep_saving(
    keeper: Keeper,
    project: Arc<dyn Project>,
    mut tail: watch::Receiver<Tail>,
    at_once: bool,
) {
    let (mut saved, mut pause) = match at_once {
        true => (0, Duration::ZERO),
        false => (tail.borrow().frame.seq, SAVE_EVERY),
    };
    loop {
        let ended = timeout(pause, tail.wait_for(Tail::ended)).await.is_ok();
        let seen = tail.borrow().frame.seq;
        if ended {
            let _ = keeper.save(project, "After a terminal closed").await;
            return;
        }
        if seen != saved {
            let begun = Instant::now();
            let save = keeper.save(project.clone(), "While a terminal was open");
            if save.await.is_ok() {
                saved = seen;
            }
            // Where every file has to be read each time, this is at most a twentieth of it.
            pause = SAVE_EVERY.max(begun.elapsed() * 20);
        }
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
    let mut next_frame = Instant::now() + FRAME_TIME;
    let mut read = 0;
    let mut held = 0;
    // User input and query answers must not interleave, even on a short
    // write. Neither is allowed to stop the PTY reader.
    let mut sending: Option<Pin<Box<dyn Future<Output = ()> + Send + '_>>> = None;
    loop {
        tokio::select! {
            _ = sleep_until(next_frame), if read != 0 || held != 0 => {
                // An interrupted synchronized update must not hide the shell.
                if display.synchronized() && held < 3 {
                    held += 1;
                } else {
                    publish(output, display);
                    held = 0;
                }
                read = 0;
                next_frame = Instant::now() + FRAME_TIME;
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
                            next_frame = Instant::now() + FRAME_TIME;
                            read = 0;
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
            // Let the pipe apply backpressure to a busy writer, not to input or resize.
            result = pty.read(&mut buffer), if read < BYTES_PER_FRAME => {
                let count = match result {
                    Ok(0) => return,
                    Ok(n) => n,
                    Err(error) => {
                        tracing::warn!(kind = ?error.kind(), "a terminal stopped sending output");
                        return;
                    }
                };
                display.process(&buffer[..count]);
                read += count;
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
