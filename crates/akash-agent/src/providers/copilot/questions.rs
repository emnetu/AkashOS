//! One program for questions. Only the empty conversation is shared, and only
//! until somebody takes it. Its next owner can never see a previous question.

use std::{
    pin::pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use akash_fs::AkashFs;
use akash_kernel::{Kernel, SharedKernel};
use akash_proto::ProviderId;
use copilot_sdk::{Client, session::Session};
use tokio::{
    sync::{Notify, mpsc, oneshot, watch},
    task::JoinSet,
    time::{sleep, timeout},
};

use super::{
    Access, Call, END_TIMEOUT, Problem, Runtime, TURN_TIMEOUT, config, failure, report, select,
    session_id,
};
use crate::{
    Agent,
    providers::{Text, prompt},
};

const IDLE: Duration = Duration::from_secs(10 * 60);
const AFTER_FAILURE: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(in crate::providers) struct Questions {
    programs: Mutex<Programs>,
    closing: Notify,
}

#[derive(Default)]
struct Programs {
    warm: Option<Warm>,
    running: JoinSet<()>,
    closed: bool,
}

impl Drop for Programs {
    fn drop(&mut self) {
        // Owners without a shutdown phase still leave the cleanup tasks running.
        self.running.detach_all();
    }
}

struct Warm {
    used: watch::Sender<()>,
    next: mpsc::Sender<Request>,
}

type Request = oneshot::Sender<Call<Conversation>>;

impl Agent {
    /// No text, storage access or waiting on the keystroke path.
    pub fn warm(&self, provider: Option<ProviderId>) {
        if provider != Some(ProviderId::Copilot) {
            self.providers.questions.stop();
            return;
        }
        #[cfg(feature = "test-hooks")]
        if self.providers.project_test {
            return;
        }
        if let Ok(login) = self.providers.login.try_lock()
            && login.is_none()
        {
            self.providers.questions.touch(self);
        }
    }

    /// Stop answering and wait for the CLI to delete its conversations.
    /// Dropping this wait at the service's deadline aborts any stuck programs.
    pub async fn close_questions(&self) {
        let questions = &self.providers.questions;
        let mut running = {
            let mut programs = questions.programs();
            programs.closed = true;
            questions.closing.notify_waiters();
            programs.warm = None;
            std::mem::take(&mut programs.running)
        };
        while running.join_next().await.is_some() {}
    }
}

impl Questions {
    fn programs(&self) -> MutexGuard<'_, Programs> {
        self.programs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub async fn closing(&self) {
        let closing = self.closing.notified();
        if !self.programs().closed {
            closing.await;
        }
    }

    pub fn stop(&self) {
        self.programs().warm = None;
    }

    fn touch(&self, agent: &Agent) {
        let mut programs = self.programs();
        if programs.closed {
            return;
        }
        if let Some(warm) = &programs.warm
            && !warm.used.is_closed()
        {
            warm.used.send_replace(());
        } else {
            programs.start(agent);
        }
    }

    pub async fn take(&self, agent: &Agent) -> Call<Conversation> {
        let next = {
            let mut programs = self.programs();
            if programs.closed {
                return Err(Problem::Interrupted);
            }
            match &programs.warm {
                Some(warm) if !warm.next.is_closed() => warm.next.clone(),
                _ => programs.start(agent).next.clone(),
            }
        };
        let (give, take) = oneshot::channel();
        next.send(give).await.map_err(|_| Problem::Disconnected)?;
        take.await.map_err(|_| Problem::Disconnected)?
    }
}

impl Programs {
    fn start(&mut self, agent: &Agent) -> &Warm {
        // A previous provider choice may still be finishing its last deletion.
        while self.running.try_join_next().is_some() {}
        let (used, activity) = watch::channel(());
        let (next, requests) = mpsc::channel(1);
        let service = Service {
            activity,
            requests,
            kernel: agent.kernel.clone(),
            fs: agent.fs.clone(),
        };
        self.running.spawn(service.run());
        self.warm.insert(Warm { used, next })
    }
}

struct Service {
    activity: watch::Receiver<()>,
    requests: mpsc::Receiver<Request>,
    kernel: SharedKernel,
    fs: Arc<AkashFs>,
}

async fn stopped(activity: &mut watch::Receiver<()>) {
    while activity.changed().await.is_ok() {}
}

impl Service {
    async fn run(mut self) {
        let result = self.serve().await;
        self.requests.close();
        while let Some(waiting) = self.requests.recv().await {
            let _ = waiting.send(Err(result.err().unwrap_or(Problem::Disconnected)));
        }
        if result.is_err() {
            // Keep only the typing channel open. A question sees the closed
            // request channel and can start a new program immediately.
            let _ = timeout(AFTER_FAILURE, stopped(&mut self.activity)).await;
        }
    }

    async fn start(&mut self) -> Call<(Runtime, String)> {
        let kernel = self.kernel.as_ref();
        let Some(Access::Copilot(identity)) = Access::load(&self.fs, kernel, ProviderId::Copilot)?
        else {
            return Err(Problem::Missing);
        };
        let start = Runtime::start(identity.home(kernel)?, kernel.workloads());
        tokio::select! {
            biased;
            () = stopped(&mut self.activity) => Err(Problem::Disconnected),
            started = timeout(TURN_TIMEOUT, start) => {
                Ok((started.map_err(|_| Problem::Timeout)??, identity.id))
            }
        }
    }

    async fn serve(&mut self) -> Call<()> {
        let (mut runtime, mut account) = self.start().await?;
        let mut busy = JoinSet::new();
        let result = loop {
            let ready = prepare(
                &runtime.client,
                &account,
                self.kernel.as_ref(),
                &mut self.activity,
            )
            .await;
            let mut session = match ready {
                Ok(session) => session,
                Err(problem) => break Err(problem),
            };
            let Some(waiting) = self.next(&mut busy).await else {
                self.requests.close();
                break Runtime::delete(&runtime.client, session.id().as_str()).await;
            };
            // A program lost while idle can be replaced, never a submitted turn.
            if runtime.program.ended() {
                let old = session.id().to_string();
                drop(session);
                let restart = async {
                    (runtime, account) = self.start().await?;
                    let _ = Runtime::delete(&runtime.client, &old).await;
                    prepare(
                        &runtime.client,
                        &account,
                        self.kernel.as_ref(),
                        &mut self.activity,
                    )
                    .await
                };
                session = match restart.await {
                    Ok(session) => session,
                    Err(problem) => {
                        let _ = waiting.send(Err(problem));
                        break Err(problem);
                    }
                };
            }
            let (finished, end) = oneshot::channel();
            let (reply, deleted) = oneshot::channel();
            let session = Arc::new(session);
            let _ = waiting.send(Ok(Conversation {
                session: session.clone(),
                finished,
                deleted,
            }));
            let client = runtime.client.clone();
            let mut activity = self.activity.clone();
            // Preparation of the next empty session never waits for this
            // question's stream or its deletion.
            busy.spawn(async move {
                let complete = tokio::select! {
                    result = end => result.unwrap_or(false),
                    () = stopped(&mut activity) => false,
                };
                let idle =
                    complete || matches!(timeout(END_TIMEOUT, session.abort()).await, Ok(Ok(())));
                let result = Runtime::delete(&client, session.id().as_str()).await;
                let _ = reply.send(result);
                // A refused deletion belongs to this question alone. Retire
                // the program if we couldn't stop it writing, either.
                if idle { Ok(()) } else { result }
            });
        };
        self.requests.close();
        // Keep the CLI and its private home until all used sessions are gone.
        while busy.join_next().await.is_some() {}
        runtime.program.kill().await?;
        if let Some(home) = runtime.home {
            home.close().map_err(|_| Problem::Scratch)?;
        }
        result
    }

    async fn next(&mut self, busy: &mut JoinSet<Call<()>>) -> Option<Request> {
        loop {
            tokio::select! {
                biased;
                changed = self.activity.changed() => changed.ok()?,
                Some(ended) = busy.join_next() => ended.ok()?.ok()?,
                request = self.requests.recv() => {
                    let request = request?;
                    if !request.is_closed() {
                        return Some(request);
                    }
                }
                () = sleep(IDLE) => return None,
            }
        }
    }
}

async fn prepare(
    client: &Client,
    account: &str,
    kernel: &dyn Kernel,
    activity: &mut watch::Receiver<()>,
) -> Call<Session> {
    let id = session_id(kernel)?;
    let options = config(prompt::SYSTEM)
        .with_events(|e| e.with_streaming(true))
        .with_session_id(id.clone());
    let ready = async {
        let session = client.create_session(options).await.map_err(failure)?;
        select(&session, account.to_owned()).await?;
        Ok(session)
    };
    let result = tokio::select! {
        biased;
        () = stopped(activity) => Err(Problem::Disconnected),
        result = timeout(TURN_TIMEOUT, ready) => result.unwrap_or(Err(Problem::Timeout)),
    };
    if result.is_err() {
        let _ = Runtime::delete(client, &id).await;
    }
    result
}

pub(in crate::providers) struct Conversation {
    session: Arc<Session>,
    finished: oneshot::Sender<bool>,
    deleted: oneshot::Receiver<Call<()>>,
}

impl Conversation {
    pub async fn speak(&mut self, input: String, out: &mut impl Text) -> Call<()> {
        tokio::select! {
            biased;
            () = self.finished.closed() => Err(Problem::Disconnected),
            answer = stream(&self.session, input, out) => answer,
        }
    }

    /// Dropping a turn without finishing it also aborts generation.
    pub async fn finish(self, complete: bool) -> Call<()> {
        // On sign-out the service has already begun the abort and deletion.
        let _ = self.finished.send(complete);
        self.deleted.await.map_err(|_| Problem::Undeleted)?
    }
}

async fn stream(session: &Session, input: String, out: &mut impl Text) -> Call<()> {
    let mut events = session.subscribe();
    let mut answer = pin!(session.send_and_wait(input));
    let mut heard = false;
    loop {
        tokio::select! {
            biased;
            event = events.recv() => {
                let event = event.map_err(|_| Problem::Offline)?;
                if event.agent_id.as_ref().is_some_and(|id| !id.is_empty()) {
                    return Err(Problem::Rejected);
                }
                match event.event_type.as_str() {
                    "assistant.message_delta" => {
                        let delta = event.data["deltaContent"].as_str().ok_or(Problem::Interrupted)?;
                        out.delta(delta).await?;
                        heard = true;
                    }
                    "assistant.message" if !heard => {
                        let text = event.data["content"].as_str().ok_or(Problem::Interrupted)?;
                        out.delta(text).await?;
                        heard = true;
                    }
                    "session.error" => return Err(report(&event.data).unwrap_or(Problem::Rejected)),
                    "tool.execution_start" | "subagent.started" => return Err(Problem::Rejected),
                    _ => {}
                }
            }
            result = &mut answer => {
                let response = result.map_err(failure)?;
                if !heard && let Some(event) = response {
                    let text = event.data["content"].as_str().ok_or(Problem::InvalidOutput)?;
                    out.delta(text).await?;
                }
                return Ok(());
            }
        }
    }
}
