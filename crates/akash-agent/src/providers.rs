use std::time::Duration;

use akash_kernel::Kernel;
use akash_proto::{
    AgentEvent, CardKind, Connect, ConnectMethod, Notice, NoticeReason, Provenance, ProviderId,
    ProviderState, ProviderStatus, Stage, Timing, ViewPlan, ViewSpec,
};
use tokio::{
    sync::{Mutex, mpsc},
    time::timeout,
};

use crate::{Agent, AgentError, Result, gather::Selection, notice, thinking};

mod api;
mod copilot;
mod numbers;
mod prompt;
#[cfg(test)]
mod tests;
mod vault;

use api::Api;
use vault::Access;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const TURN_TIMEOUT: Duration = Duration::from_secs(35);

fn model(id: ProviderId) -> &'static str {
    match id {
        ProviderId::Claude => "claude-haiku-5-5",
        ProviderId::Gpt | ProviderId::Copilot => "gpt-6.1-terra",
    }
}

type Call<T> = std::result::Result<T, Problem>;

#[derive(Debug, thiserror::Error)]
enum Problem {
    #[cfg(any(test, feature = "test-hooks"))]
    #[error("AKASH_TEST_PROVIDER_URL must be a loopback HTTP origin with a port.")]
    TestEndpoint,
    #[error("Choose a supported connection method for this provider.")]
    Method,
    #[error("Enter an API key without spaces or line breaks.")]
    InvalidKey,
    #[error("Could not read or protect the saved connection. Reconnect this provider.")]
    Storage,
    #[error("Connect this provider before asking.")]
    Missing,
    #[error("Install a compatible GitHub Copilot CLI and make it available on PATH.")]
    Cli,
    #[error("Copilot needs a private memory filesystem. Check AKASH_SCRATCH.")]
    Scratch,
    #[error(
        "Sign in with the GitHub Copilot CLI and reconnect. Secure credential storage is required."
    )]
    SignIn,
    #[error("Check your connection and try again.")]
    Offline,
    #[error("The provider is temporarily unavailable. Try again later or use the local composer.")]
    Outage,
    #[error("The provider took too long. Try again or use the local composer.")]
    Timeout,
    #[error("The provider's rate limit was reached. Please try again later.")]
    RateLimit,
    #[error("Check your credentials and access to this model.")]
    Rejected,
    #[error("The matching items could not be sent safely.")]
    InvalidInput,
    #[error("The provider returned an invalid view twice. Try the local composer.")]
    InvalidOutput,
}

impl From<Problem> for AgentError {
    fn from(problem: Problem) -> Self {
        Self::Provider(problem.to_string())
    }
}

impl From<Problem> for Notice {
    fn from(problem: Problem) -> Self {
        let reason = match problem {
            Problem::Offline | Problem::Outage | Problem::Timeout | Problem::Cli => {
                NoticeReason::ProviderUnreachable
            }
            Problem::InvalidInput | Problem::InvalidOutput => NoticeReason::InvalidView,
            Problem::Storage => NoticeReason::Internal,
            Problem::RateLimit => NoticeReason::UsageLimit,
            _ => NoticeReason::ProviderRejected,
        };
        notice(reason, &problem.to_string(), true)
    }
}

fn status(id: ProviderId, state: ProviderState) -> ProviderStatus {
    let (label, maker, method) = match id {
        ProviderId::Claude => ("Claude", "Anthropic", ConnectMethod::ApiKey),
        ProviderId::Gpt => ("GPT", "OpenAI", ConnectMethod::ApiKey),
        ProviderId::Copilot => ("Copilot", "GitHub", ConnectMethod::SignIn),
    };
    ProviderStatus {
        id,
        label: label.into(),
        maker: maker.into(),
        methods: vec![method],
        state,
    }
}

fn connected(id: ProviderId, access: &Access) -> ProviderState {
    ProviderState::Connected {
        model: model(id).into(),
        account: access.account(),
        method: match access {
            Access::ApiKey(_) => ConnectMethod::ApiKey,
            Access::Copilot(_) => ConnectMethod::SignIn,
        },
    }
}

pub(super) struct Providers {
    api: Api,
    login: Mutex<Option<copilot::Pending>>,
}

impl Providers {
    pub fn new() -> Result<Self> {
        Ok(Self {
            api: Api::new()?,
            login: Mutex::new(None),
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
        *guard = None;
        let record = result.map_err(|_| Problem::SignIn)??;
        record.save(&self.fs)?;
        Ok(None)
    }

    async fn state(&self, id: ProviderId) -> Call<ProviderState> {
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
                match timeout(CONNECT_TIMEOUT, copilot::connect(self.kernel.clone()))
                    .await
                    .map_err(|_| Problem::Timeout)??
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
        access.protect(self.kernel.as_ref(), id)?.save(&self.fs)?;
        Ok(status(id, connected(id, &access)))
    }

    pub async fn disconnect(&self, id: ProviderId) -> Result<ProviderStatus> {
        if id == ProviderId::Copilot {
            *self.providers.login.lock().await = None;
        }
        Access::remove(&self.fs, id)?;
        Ok(status(id, ProviderState::Disconnected))
    }

    pub(super) async fn model_view(
        &self,
        provider: ProviderId,
        selection: Selection,
        id: String,
        out: &mpsc::Sender<AgentEvent>,
        timing: &mut Timing,
    ) -> std::result::Result<ViewSpec, Notice> {
        if provider == ProviderId::Copilot && self.pending_login().await?.is_some() {
            return Err(Problem::SignIn.into());
        }
        let access =
            Access::load(&self.fs, self.kernel.as_ref(), provider)?.ok_or(Problem::Missing)?;
        let model = Model {
            provider,
            access,
            api: &self.providers.api,
            kernel: self.kernel.as_ref(),
        };
        model
            .compose(selection, id, || self.kernel.uptime_us(), out, timing)
            .await
    }
}

struct Model<'a> {
    provider: ProviderId,
    access: Access,
    api: &'a Api,
    kernel: &'a dyn Kernel,
}

impl Model<'_> {
    async fn request(&self, system: &str, input: &str) -> Call<ViewPlan> {
        let text = match &self.access {
            Access::ApiKey(key) => self.api.complete(self.provider, key, system, input).await?,
            Access::Copilot(account) => {
                copilot::complete(self.kernel, account, system, input).await?
            }
        };
        let plan: ViewPlan = serde_json::from_str(&text).map_err(|_| Problem::InvalidOutput)?;
        if plan.cards.iter().all(|card| card.items.is_empty()) {
            return Err(Problem::InvalidOutput);
        }
        if let Access::ApiKey(key) = &self.access
            && serde_json::to_string(&plan)
                .map_err(|_| Problem::InvalidOutput)?
                .contains(key.as_str())
        {
            return Err(Problem::InvalidOutput);
        }
        Ok(plan)
    }

    async fn compose(
        &self,
        mut selection: Selection,
        id: String,
        uptime_us: impl Fn() -> u64,
        out: &mpsc::Sender<AgentEvent>,
        timing: &mut Timing,
    ) -> std::result::Result<ViewSpec, Notice> {
        let mut system = prompt::system();
        let input = prompt::input(&mut selection)?;
        let wire = input.to_string();
        for attempt in 0..2 {
            if attempt > 0 {
                thinking(out, Stage::Composing).await?;
            }
            let start = uptime_us();
            let result = timeout(TURN_TIMEOUT, self.request(&system, &wire)).await;
            timing.compose_ms += uptime_us().saturating_sub(start) as f64 / 1000.0;
            let mut plan = match result.map_err(|_| Problem::Timeout)? {
                Ok(plan) => plan,
                Err(Problem::InvalidOutput) => {
                    system.push_str("\nCorrect the previous invalid output. Provide a single complete ViewPlan JSON object with real items and no extra fields.");
                    continue;
                }
                Err(problem) => return Err(problem.into()),
            };
            thinking(out, Stage::Checking).await?;
            let start = uptime_us();
            // The surface otherwise defaults an omitted window to 30 days,
            // even when the supplied reading was for a week.
            for card in &mut plan.cards {
                if matches!(card.kind, CardKind::Metric | CardKind::Chart)
                    && card.window_days.is_none()
                    && card.window_ended_days_ago.is_none()
                {
                    card.window_days = Some(selection.intent.days);
                }
            }
            let provenance = Provenance::Model {
                provider: self.provider,
                model: model(self.provider).into(),
            };
            let checked = selection
                .resolve(plan, id.clone(), provenance)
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
