use std::{num::NonZeroU16, pin::pin, sync::Arc, time::Duration};

use akash_kernel::Kernel;
#[cfg(test)]
use akash_proto::{AgentEvent, Provenance, Stage, ViewPlan};
use akash_proto::{
    Connect, ConnectMethod, MemoryCue, Named, Notice, NoticeReason, ProviderId, ProviderState,
    ProviderStatus, Sentence, Timing, ViewSpec,
};
use tokio::{
    sync::{Mutex, Notify},
    time::timeout,
};

use crate::{Agent, AgentError, Result, Speaker, Telling, notice};
#[cfg(test)]
use crate::{gather::Selection, thinking};
#[cfg(test)]
use tokio::sync::mpsc;

mod api;
mod chatgpt;
mod copilot;
mod notice;
mod numbers;
mod prompt;
#[cfg(test)]
mod tests;
mod vault;
mod worker;

use api::Api;
use vault::Access;
pub use worker::Workers;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const COPILOT_SIGN_IN_TIMEOUT: Duration = Duration::from_secs(30);
const TURN_TIMEOUT: Duration = Duration::from_secs(35);

fn model(id: ProviderId) -> &'static str {
    match id {
        ProviderId::Claude => "claude-haiku-5-5",
        ProviderId::Gpt | ProviderId::Copilot => "gpt-6.1-terra",
    }
}

type Call<T> = std::result::Result<T, Problem>;

#[derive(Clone, Copy, Debug, thiserror::Error)]
enum Problem {
    #[cfg(any(test, feature = "test-hooks"))]
    #[error("AKASH_TEST_PROVIDER_URL must be a loopback HTTP origin with a port.")]
    TestEndpoint,
    #[cfg(feature = "test-hooks")]
    #[error("Only the local project stand-in is available in this test. No model is connected.")]
    ProjectTest,
    #[error("Choose a supported connection method for this provider.")]
    Method,
    #[error("Open AkashOS on its local port to sign in with ChatGPT.")]
    Callback,
    #[error("This ChatGPT sign-in is invalid or expired. Start again.")]
    Authorization,
    #[error("That's a different ChatGPT account. Sign in again to register it separately.")]
    OtherAccount,
    #[error("ChatGPT plan access was not granted. Sign in again or use an OpenAI API key.")]
    Permission,
    #[error("Your ChatGPT session has ended. Sign in again.")]
    Expired,
    #[error("Disconnect GPT before starting another connection.")]
    DisconnectFirst,
    #[error("This ChatGPT account or workspace cannot use its plan for this request.")]
    PlanUnavailable,
    #[error(
        "Disconnected here. Revocation was not confirmed. Disconnect AkashOS in ChatGPT settings too."
    )]
    Revocation,
    #[error("The answer was cut off on its way here. Try again, or ask without a model.")]
    Interrupted,
    #[error("Enter an API key without spaces or line breaks.")]
    InvalidKey,
    #[error("Could not read or protect the saved connection. Reconnect this provider.")]
    Storage,
    #[error("The saved connection can no longer be opened. Connect this provider again.")]
    Unreadable,
    #[error("Connect this provider before asking.")]
    Missing,
    #[error("This provider was disconnected in the meantime. Connect it again to use it.")]
    Disconnected,
    #[error("Install a compatible GitHub Copilot CLI and make it available on PATH.")]
    Cli,
    #[error("The GitHub code expired. Start again for a new code.")]
    CodeExpired,
    #[error("GitHub didn't confirm the sign-in. Try again with an account that can use Copilot.")]
    NotApproved,
    #[error("Copilot needs a private memory filesystem. Check AKASH_SCRATCH.")]
    Scratch,
    #[error(
        "Sign in with the GitHub Copilot CLI and reconnect. Secure credential storage is required."
    )]
    SignIn,
    #[error(
        "Copilot did not confirm that this conversation was deleted. Check your sessions in the GitHub Copilot CLI."
    )]
    Undeleted,
    #[error("Check your connection and try again.")]
    Offline,
    #[error("The AI service is down for the moment. Try again later, or ask without a model.")]
    Outage,
    #[error("The AI service took too long to respond. Try again, or ask without a model.")]
    Timeout,
    #[error("Your AI account won't take more questions right now. Try again in a while.")]
    RateLimit,
    #[error("Check your credentials and access to this model.")]
    Rejected,
    #[error("The matching items could not be sent safely.")]
    InvalidInput,
    #[error(
        "The model answered twice with something AkashOS can't show. Try asking without a model."
    )]
    InvalidOutput,
}

impl Problem {
    fn github_sign_in(self, expired: bool) -> Self {
        match self {
            Self::Timeout | Self::Rejected if expired => Self::CodeExpired,
            Self::Rejected => Self::NotApproved,
            other => other,
        }
    }
}

impl From<Problem> for AgentError {
    fn from(problem: Problem) -> Self {
        Self::Provider(problem.to_string())
    }
}

impl From<Problem> for Notice {
    fn from(problem: Problem) -> Self {
        let reason = match problem {
            Problem::Offline
            | Problem::Outage
            | Problem::Timeout
            | Problem::Cli
            | Problem::Interrupted => NoticeReason::ProviderUnreachable,
            Problem::InvalidInput | Problem::InvalidOutput => NoticeReason::InvalidView,
            Problem::Storage | Problem::Unreadable | Problem::Undeleted => NoticeReason::Internal,
            Problem::RateLimit => NoticeReason::UsageLimit,
            _ => NoticeReason::ProviderRejected,
        };
        notice(reason, &problem.to_string(), true)
    }
}

fn status(id: ProviderId, state: ProviderState) -> ProviderStatus {
    use ConnectMethod::{ApiKey, SignIn};
    let (label, maker, methods) = match id {
        ProviderId::Claude => ("Claude", "Anthropic", vec![ApiKey]),
        ProviderId::Gpt => ("GPT", "OpenAI", vec![SignIn, ApiKey]),
        ProviderId::Copilot => ("Copilot", "GitHub", vec![SignIn]),
    };
    ProviderStatus {
        id,
        label: label.into(),
        maker: maker.into(),
        methods,
        state,
    }
}

fn connected(id: ProviderId, access: &Access) -> ProviderState {
    ProviderState::Connected {
        model: access.model(id).into(),
        account: access.account(),
        method: match access {
            Access::ApiKey(_) => ConnectMethod::ApiKey,
            Access::ChatGpt(_) | Access::Copilot(_) => ConnectMethod::SignIn,
        },
    }
}

pub(super) struct Providers {
    api: Api,
    #[cfg(feature = "test-hooks")]
    project_test: bool,
    login: Mutex<Option<copilot::Pending>>,
    gpt: Arc<Mutex<chatgpt::Login>>,
    // Held only while a connection is saved or removed.
    changing: Mutex<()>,
    signed_out: SignedOut,
}

// Tells the running requests of one provider that its connection has gone.
#[derive(Default)]
struct SignedOut {
    claude: Notify,
    gpt: Notify,
    copilot: Notify,
}

impl SignedOut {
    fn of(&self, id: ProviderId) -> &Notify {
        match id {
            ProviderId::Claude => &self.claude,
            ProviderId::Gpt => &self.gpt,
            ProviderId::Copilot => &self.copilot,
        }
    }
}

impl Providers {
    pub fn new() -> Result<Self> {
        Ok(Self {
            api: Api::new()?,
            #[cfg(feature = "test-hooks")]
            project_test: worker::ProjectTest::enabled().map_err(AgentError::Provider)?,
            login: Mutex::new(None),
            gpt: Arc::default(),
            changing: Mutex::default(),
            signed_out: SignedOut::default(),
        })
    }
}

impl Agent {
    async fn pending_login(&self) -> Call<Option<ProviderState>> {
        let mut guard = self.providers.login.lock().await;
        let Some(login) = guard.as_mut() else {
            return Ok(None);
        };
        if !login.task.is_finished() {
            return Ok(Some(login.state.clone()));
        }
        let result = (&mut login.task).await;
        let expired = matches!(
            login.state,
            ProviderState::AwaitingSignIn { expires_ms, .. } if self.kernel.now_ms() >= expires_ms
        );
        *guard = None;
        let record = result
            .map_err(|_| Problem::SignIn)?
            .map_err(|problem| problem.github_sign_in(expired))?;
        record.save(&self.fs)?;
        Ok(None)
    }

    async fn state(&self, id: ProviderId) -> Call<ProviderState> {
        #[cfg(feature = "test-hooks")]
        if self.providers.project_test {
            return Ok(match id {
                ProviderId::Copilot => ProviderState::Connected {
                    model: worker::ProjectTest::NAME.into(),
                    account: None,
                    method: ConnectMethod::SignIn,
                },
                _ => ProviderState::Disconnected,
            });
        }
        if id == ProviderId::Gpt
            && let Some(pending) = self
                .providers
                .gpt
                .lock()
                .await
                .status(self.kernel.as_ref())?
        {
            return Ok(pending);
        }
        if id == ProviderId::Copilot
            && let Some(pending) = self.pending_login().await?
        {
            return Ok(pending);
        }
        Ok(match Access::load(&self.fs, self.kernel.as_ref(), id)? {
            Some(access) => connected(id, &access),
            None => ProviderState::Disconnected,
        })
    }

    pub async fn providers(&self) -> Vec<ProviderStatus> {
        let mut statuses = vec![];
        for id in [ProviderId::Claude, ProviderId::Gpt, ProviderId::Copilot] {
            let state = self
                .state(id)
                .await
                .unwrap_or_else(|problem| ProviderState::Failed {
                    message: problem.to_string(),
                });
            statuses.push(status(id, state));
        }
        statuses
    }

    pub async fn connect(&self, id: ProviderId, how: Connect) -> Result<ProviderStatus> {
        self.connect_at(id, how, None).await
    }

    /// Only the guarded service knows the browser-facing port, which can
    /// differ from the listener's port in a container.
    pub async fn connect_at(
        &self,
        id: ProviderId,
        how: Connect,
        port: Option<NonZeroU16>,
    ) -> Result<ProviderStatus> {
        #[cfg(feature = "test-hooks")]
        if self.providers.project_test {
            return Err(Problem::ProjectTest.into());
        }
        let gpt = if id == ProviderId::Gpt {
            let mut login = self.providers.gpt.lock().await;
            if matches!(how, Connect::SignIn) {
                let state = login.start(self, port.ok_or(Problem::Callback)?)?;
                return Ok(status(id, state));
            }
            if matches!(login.status(self.kernel.as_ref()), Ok(Some(_)))
                || matches!(
                    vault::readable(Access::load(&self.fs, self.kernel.as_ref(), id))?,
                    Some(Access::ChatGpt(_))
                )
            {
                return Err(Problem::DisconnectFirst.into());
            }
            Some(login)
        } else {
            None
        };
        // From here on, disconnecting in another window wins.
        let mut signed_out = pin!(self.providers.signed_out.of(id).notified());
        let access = match (id, how) {
            (ProviderId::Claude | ProviderId::Gpt, Connect::ApiKey { key }) => {
                let access = Access::key(key)?;
                if let Access::ApiKey(key) = &access {
                    timeout(CONNECT_TIMEOUT, self.providers.api.verify(id, key))
                        .await
                        .map_err(|_| Problem::Timeout)??;
                }
                access
            }
            (ProviderId::Copilot, Connect::SignIn) => {
                let mut guard = self.providers.login.lock().await;
                *guard = None;
                match timeout(
                    COPILOT_SIGN_IN_TIMEOUT,
                    copilot::connect(self.kernel.clone()),
                )
                .await
                .map_err(|_| Problem::Timeout)?
                .map_err(|problem| problem.github_sign_in(false))?
                {
                    copilot::Connection::Ready(access) => access,
                    copilot::Connection::Waiting(login) => {
                        let state = login.state.clone();
                        *guard = Some(login);
                        return Ok(status(id, state));
                    }
                }
            }
            _ => return Err(Problem::Method.into()),
        };
        let record = access.protect(self.kernel.as_ref(), id)?;
        let _alone = self.providers.changing.lock().await;
        if signed_out.as_mut().enable() {
            return Err(Problem::Disconnected.into());
        }
        record.save(&self.fs)?;
        if let Some(mut login) = gpt {
            *login = chatgpt::Login::default();
        }
        Ok(status(id, connected(id, &access)))
    }

    pub async fn disconnect(&self, id: ProviderId) -> Result<ProviderStatus> {
        #[cfg(feature = "test-hooks")]
        if self.providers.project_test {
            return Err(Problem::ProjectTest.into());
        }
        if id == ProviderId::Gpt {
            self.disconnect_gpt().await?;
        } else {
            if id == ProviderId::Copilot {
                *self.providers.login.lock().await = None;
            }
            let _alone = self.providers.changing.lock().await;
            let removed = Access::remove(&self.fs, id);
            // Only now, or a request could still start with the old connection
            // and miss the signal.
            self.providers.signed_out.of(id).notify_waiters();
            removed?;
        }
        Ok(status(id, ProviderState::Disconnected))
    }

    /// Has a model say something about what is already shown, sentence by sentence.
    pub(super) async fn tell<C: Fn() -> f64>(
        &self,
        telling: Telling,
        memories: &[MemoryCue],
        speaker: &mut Speaker<'_, C>,
        timing: &mut Timing,
    ) -> std::result::Result<(), Notice> {
        let provider = telling.coming.provider;
        // Subscribe before reading the credential. Signing out must also stop who speaks.
        let signed_out = self.providers.signed_out.of(provider).notified();
        let model = self.connected_model(provider).await?;
        tokio::select! {
            biased;
            _ = signed_out => Err(Problem::Missing.into()),
            told = model.tell(telling, memories, speaker) => told,
        }?;
        timing.compose_ms = timing.compose_ms.max(speaker.first_ms.unwrap_or_default());
        Ok(())
    }

    async fn connected_model(&self, provider: ProviderId) -> Call<Model<'_>> {
        #[cfg(feature = "test-hooks")]
        if self.providers.project_test {
            return Err(Problem::ProjectTest);
        }
        if provider == ProviderId::Copilot && self.pending_login().await?.is_some() {
            return Err(Problem::SignIn);
        }
        Ok(Model {
            provider,
            access: self.access(provider).await?,
            api: &self.providers.api,
            kernel: self.kernel.as_ref(),
        })
    }

    /// The saved connection, fit for one request. A plan's token may be a new one by the next.
    async fn access(&self, provider: ProviderId) -> Call<Access> {
        if provider == ProviderId::Gpt {
            return self.gpt_access().await;
        }
        Access::load(&self.fs, self.kernel.as_ref(), provider)?.ok_or(Problem::Missing)
    }
}

struct Model<'a> {
    provider: ProviderId,
    access: Access,
    api: &'a Api,
    kernel: &'a dyn Kernel,
}

impl Model<'_> {
    async fn complete(&self, system: &str, input: &str) -> Call<String> {
        let text = match &self.access {
            Access::ApiKey(key) => self.api.complete(self.provider, key, system, input).await?,
            Access::ChatGpt(session) => self.api.complete_plan(session, system, input).await?,
            Access::Copilot(account) => {
                copilot::complete(self.kernel, account, system, input).await?
            }
        };
        if self.access.echoed_by(&text) {
            return Err(Problem::InvalidOutput);
        }
        Ok(text)
    }

    #[cfg(test)]
    async fn request(&self, system: &str, input: &str) -> Call<ViewPlan> {
        let text = self.complete(system, input).await?;
        let plan: ViewPlan = serde_json::from_str(&text).map_err(|_| Problem::InvalidOutput)?;
        if plan.cards.iter().all(|card| card.items.is_empty())
            || self
                .access
                .echoed_by(&serde_json::to_string(&plan).map_err(|_| Problem::InvalidOutput)?)
        {
            return Err(Problem::InvalidOutput);
        }
        Ok(plan)
    }

    async fn tell<C: Fn() -> f64>(
        &self,
        telling: Telling,
        memories: &[MemoryCue],
        speaker: &mut Speaker<'_, C>,
    ) -> std::result::Result<(), Notice> {
        let Telling {
            coming,
            mut selection,
            view,
        } = telling;
        let mut input = prompt::input(&mut selection, memories)?;
        input["already_shown"] = prompt::shown(&view);
        let system = prompt::words(coming.room);
        let text = timeout(TURN_TIMEOUT, self.complete(&system, &input.to_string())).await;
        let text = text.map_err(|_| Problem::Timeout)??;
        let known: Vec<_> = selection.hits.iter().map(|hit| &hit.item).collect();
        let mut said = false;
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let Ok(line) = serde_json::from_str::<prompt::Line>(line) else {
                continue;
            };
            let about = known
                .iter()
                .filter(|item| line.about.contains(&item.id))
                .map(|item| Named {
                    id: item.id.clone(),
                    title: item.title.clone(),
                });
            let sentence = Sentence {
                about: about.take(4).collect(),
                text: line.says,
            };
            // Only the sentence is new. The cards are what its numbers are held against.
            let about_it = ViewSpec {
                summary: Some(sentence.text.clone()),
                ..view.clone()
            };
            if akash_cards::check_sentence(&sentence, &known).is_err()
                || numbers::check(about_it, &selection, &input, false).is_err()
            {
                continue;
            }
            if !speaker
                .say(self.access.model(self.provider), sentence)
                .await
            {
                break;
            }
            said = true;
        }
        if said {
            Ok(())
        } else {
            Err(Problem::InvalidOutput.into())
        }
    }

    #[cfg(test)]
    async fn compose(
        &self,
        mut selection: Selection,
        memories: &[MemoryCue],
        id: String,
        uptime_us: impl Fn() -> u64,
        out: &mpsc::Sender<AgentEvent>,
        timing: &mut Timing,
    ) -> std::result::Result<ViewSpec, Notice> {
        let mut system = prompt::system();
        let input = prompt::input(&mut selection, memories)?;
        let wire = input.to_string();
        for attempt in 0..2 {
            if attempt > 0 {
                thinking(out, Stage::Composing).await?;
            }
            let start = uptime_us();
            let result = timeout(TURN_TIMEOUT, self.request(&system, &wire)).await;
            timing.compose_ms += uptime_us().saturating_sub(start) as f64 / 1000.0;
            let plan = match result.map_err(|_| Problem::Timeout)? {
                Ok(plan) => plan,
                Err(Problem::InvalidOutput) => {
                    system.push_str("\nCorrect the previous invalid output. Provide a single complete ViewPlan JSON object with real items and no extra fields.");
                    continue;
                }
                Err(problem) => return Err(problem.into()),
            };
            thinking(out, Stage::Checking).await?;
            let start = uptime_us();
            let provenance = Provenance::Model {
                provider: self.provider,
                model: self.access.model(self.provider).into(),
            };
            let checked = prompt::bind_window(plan, &selection)
                .and_then(|plan| selection.resolve(plan, id.clone(), provenance))
                .and_then(|view| numbers::check(view, &selection, &input, attempt == 1));
            timing.check_ms += uptime_us().saturating_sub(start) as f64 / 1000.0;
            match checked {
                Ok(view) => return Ok(view),
                Err(faults) => {
                    system.push_str("\nCorrect these errors in the previous result:");
                    for fault in faults.iter().take(4) {
                        system.push_str(&format!("\n{}: {}", fault.at, fault.problem));
                    }
                }
            }
        }
        Err(Problem::InvalidOutput.into())
    }
}
