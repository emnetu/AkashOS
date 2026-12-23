//! One PTY owner per session. HTTP connections hold only cursors into a
//! bounded replay buffer, so a slow or absent reader cannot block the shell.

mod screen;

use std::{
    collections::VecDeque,
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use akash_kernel::Terminal;
use akash_proto::{
    SessionId, TerminalClose, TerminalCursor, TerminalEvent, TerminalInput, TerminalOpen,
    TerminalOutput, TerminalResize, TerminalSession, TerminalSize,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch},
    time::timeout,
};

use crate::{Error, Result, Workspace, random_id};

const BUFFER: usize = 256 * 1024;
const EVENTS: usize = 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(3);

pub(super) struct Sessions {
    active: Arc<Mutex<Vec<Session>>>,
    slots: Arc<Semaphore>,
    listeners: Arc<Semaphore>,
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
        self.terminals
            .start(session, grant.terminal(size.cols, size.rows))
            .await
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
        }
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
        let pty = timeout(IO_TIMEOUT, connect)
            .await
            .map_err(|_| Error::Terminal)?
            .map_err(|_| Error::Terminal)?;
        let id = info.session_id.clone();
        let (output, tail) = watch::channel(Tail::new(info.clone()));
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
            // Reading must continue while a large paste is blocked on write.
            tokio::select! {
                biased;
                _ = stop => {}
                _ = apply(pty.as_ref(), &output, incoming) => {}
                _ = pump(pty.as_ref(), &output) => {}
            }
            drop(pty);
            if let Some(active) = registry.upgrade() {
                active
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .retain(|s| s.id != id);
            }
            drop(slot);
            output.send_modify(|tail| tail.push(TerminalOutput::Ended));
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

async fn apply(
    pty: &dyn Terminal,
    output: &watch::Sender<Tail>,
    mut incoming: mpsc::Receiver<Action>,
) {
    while let Some(Action { change, reply }) = incoming.recv().await {
        if reply.is_closed() {
            continue;
        }
        let result = match change {
            Change::Size(size) => pty
                .resize(size.cols, size.rows)
                .map(|()| output.send_modify(|tail| tail.push(TerminalOutput::Resized { size })))
                .map_err(|_| Error::Terminal),
            Change::Input(input) => write(pty, input.as_bytes()).await,
        };
        let _ = reply.send(result);
    }
}

async fn write(pty: &dyn Terminal, bytes: &[u8]) -> Result<()> {
    let mut written = 0;
    let total = bytes.len();
    let result = timeout(IO_TIMEOUT, async {
        while written < total {
            match pty.write(&bytes[written..]).await? {
                0 => return Err(io::ErrorKind::WriteZero.into()),
                n if n <= total - written => written += n,
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
        io::Result::Ok(())
    })
    .await;
    match result {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => {
            tracing::warn!(kind = ?error.kind(), "terminal input was interrupted");
            Err(Error::PartialInput { written, total })
        }
        Err(_) => Err(Error::PartialInput { written, total }),
    }
}

async fn pump(pty: &dyn Terminal, output: &watch::Sender<Tail>) {
    let mut buffer = [0; 8192];
    let mut screen = screen::Filter::default();
    let mut visible = Vec::with_capacity(buffer.len());
    loop {
        let count = match pty.read(&mut buffer).await {
            Ok(0) => return,
            Ok(count) => count,
            Err(error) => {
                tracing::warn!(kind = ?error.kind(), "a terminal stopped sending output");
                return;
            }
        };
        visible.clear();
        screen.push(&buffer[..count], &mut visible);
        if !visible.is_empty() {
            let bytes_b64 = STANDARD.encode(&visible);
            output.send_modify(|tail| tail.push(TerminalOutput::Output { bytes_b64 }));
        }
        tokio::task::yield_now().await;
    }
}

struct Tail {
    info: TerminalSession,
    events: VecDeque<TerminalEvent>,
    bytes: usize,
    last: u64,
}

impl Tail {
    fn new(info: TerminalSession) -> Self {
        let size = info.size;
        let mut tail = Self {
            info,
            events: VecDeque::new(),
            bytes: 0,
            last: 0,
        };
        tail.push(TerminalOutput::Resized { size });
        tail
    }

    fn push(&mut self, event: TerminalOutput) {
        match &event {
            TerminalOutput::Resized { size } => self.info.size = *size,
            TerminalOutput::Output { bytes_b64 } => self.bytes += bytes_b64.len(),
            _ => {}
        }
        self.last += 1;
        self.events.push_back(TerminalEvent {
            seq: self.last,
            event,
        });
        while self.bytes > BUFFER || self.events.len() > EVENTS {
            if let Some(TerminalEvent {
                event: TerminalOutput::Output { bytes_b64 },
                ..
            }) = self.events.pop_front()
            {
                self.bytes -= bytes_b64.len();
            }
        }
    }

    fn ended(&self) -> bool {
        matches!(
            self.events.back().map(|e| &e.event),
            Some(TerminalOutput::Ended)
        )
    }

    fn next(&self, after: u64) -> Option<TerminalEvent> {
        let start = self.last - self.events.len() as u64;
        if after < start || after > self.last {
            return Some(TerminalEvent {
                seq: start,
                event: TerminalOutput::Gap,
            });
        }
        self.events.get((after - start) as usize).cloned()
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
            if let Some(event) = self.tail.borrow_and_update().next(self.after) {
                self.after = event.seq;
                return Some(event);
            }
            self.tail.changed().await.ok()?;
        }
    }
}

#[cfg(test)]
mod tests;
