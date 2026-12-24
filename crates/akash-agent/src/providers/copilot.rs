use std::{
    env,
    path::{Path, PathBuf},
    pin::{Pin, pin},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use akash_kernel::{Kernel, KernelError, PrivateScratch, SharedKernel, Workload, Workloads};
use akash_proto::{MachineOwner, ProviderId, ProviderState};
use akash_run::Desk;
use copilot_sdk::{
    Client, ClientMode, CreateSessionOptions, Error, ErrorKind, SessionErrorKind,
    SystemMessageConfig,
    handler::DenyAllHandler,
    rpc::{
        Account, AccountAuthenticateAdvanceRequest, AccountAuthenticateBeginRequest,
        AccountAuthenticateBeginRequestGitHub, AccountAuthenticateStep, AccountKind,
        AccountSetActiveRequest, AuthenticateMethod,
    },
    session::Session,
};
use serde_json::json;
use tokio::{
    process::{Child, Command},
    sync::oneshot,
    task::JoinHandle,
    time::timeout,
};
use zeroize::Zeroizing;

use super::{
    Call, Problem, TURN_TIMEOUT,
    chatgpt::random,
    model,
    vault::{Access, Identity, Profile, Record},
};

mod questions;
#[cfg(test)]
mod tests;
mod work;

pub(super) use questions::{Conversation, Questions};
pub(super) use work::work;

// For each step of ending a conversation.
const END_TIMEOUT: Duration = Duration::from_secs(3);

/// For the program and then for the conversation of an agent. Nobody sits in front of it,
/// and on a busy computer each of them can take minutes.
const START_TIMEOUT: Duration = Duration::from_secs(180);

impl Profile {
    fn collect(home: PrivateScratch) -> Call<Self> {
        let read = |name| {
            home.read(name)
                .map(|value| value.map(Zeroizing::new))
                .map_err(|_| Problem::Scratch)
        };
        let config = read("config.json")?
            .filter(|c| !c.is_empty())
            .ok_or(Problem::SignIn)?;
        let settings = read("settings.json")?;
        home.close().map_err(|_| Problem::Scratch)?;
        Ok(Self { config, settings })
    }

    fn restore(&self, kernel: &dyn Kernel) -> Call<PrivateScratch> {
        let home = PrivateScratch::new(kernel).map_err(|_| Problem::Scratch)?;
        home.write("config.json", self.config.as_bytes())
            .map_err(|_| Problem::Scratch)?;
        if let Some(settings) = &self.settings {
            home.write("settings.json", settings.as_bytes())
                .map_err(|_| Problem::Scratch)?;
        }
        Ok(home)
    }
}

fn fresh_home(kernel: &dyn Kernel) -> Call<Option<PrivateScratch>> {
    match PrivateScratch::new(kernel) {
        Ok(dir) => Ok(Some(dir)),
        Err(KernelError::ScratchUnavailable)
            if matches!(kernel.info().vessel.as_str(), "host" | "memory") =>
        {
            Ok(None)
        }
        Err(_) => Err(Problem::Scratch),
    }
}

impl Identity {
    fn home(&self, kernel: &dyn Kernel) -> Call<Option<PrivateScratch>> {
        match &self.profile {
            Some(profile) => profile.restore(kernel).map(Some),
            // A desktop reference carried into a headless install cannot authorize it.
            None if fresh_home(kernel)?.is_some() => Err(Problem::SignIn),
            None => Ok(None),
        }
    }
}

fn cli_command(home: Option<&Path>) -> Command {
    let mut command = Command::new("copilot");
    // Ctrl+C must reach AkashOS without killing the CLI before it can delete.
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(windows)]
    {
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
    command.env_clear();
    let inherit = |key| env::var_os(key).map(|value| (key, value));
    command.envs(
        ["PATH", "LANG", "COPILOT_CLI_DIST_DIR"]
            .into_iter()
            .filter_map(inherit),
    );
    if let Some(dir) = home {
        // No inherited desktop session bus, keychain, cache or home.
        for key in [
            "COPILOT_HOME",
            "HOME",
            "TMPDIR",
            "TMP",
            "TEMP",
            "XDG_CONFIG_HOME",
            "XDG_STATE_HOME",
            "XDG_RUNTIME_DIR",
        ] {
            command.env(key, dir);
        }
        command
            .env("COPILOT_CACHE_HOME", dir.join("cache"))
            .env("XDG_CACHE_HOME", dir.join("cache"));
    } else {
        command.envs(
            [
                "SystemRoot",
                "LOCALAPPDATA",
                "APPDATA",
                "USERPROFILE",
                "HOME",
                "TMPDIR",
                "TEMP",
                "TMP",
                "XDG_CONFIG_HOME",
                "XDG_RUNTIME_DIR",
                "DBUS_SESSION_BUS_ADDRESS",
            ]
            .into_iter()
            .filter_map(inherit),
        );
    }
    command
}

// The running CLI, or what a test puts in its place.
enum Program {
    Installed(Box<Child>),
    #[cfg(test)]
    StandIn(tokio::task::JoinSet<()>),
}

impl Program {
    fn ended(&mut self) -> bool {
        match self {
            Self::Installed(child) => !matches!(child.try_wait(), Ok(None)),
            #[cfg(test)]
            Self::StandIn(task) => task.try_join_next().is_some(),
        }
    }

    async fn kill(&mut self) -> Call<()> {
        match self {
            Self::Installed(child) => child.kill().await.map_err(|_| Problem::Cli),
            #[cfg(test)]
            Self::StandIn(task) => {
                task.shutdown().await;
                Ok(())
            }
        }
    }
}

// A CLI on the SDK's stream transport. The child ends with its owner.
struct Runtime {
    client: Client,
    program: Program,
    _usage: Option<Workload>,
    home: Option<PrivateScratch>,
}

impl Runtime {
    fn launch(home: Option<&Path>) -> Call<(Client, Program)> {
        // Never launch in the user's project or inherit unrelated service secrets.
        #[cfg(windows)]
        let cwd = env::var_os("SystemRoot")
            .map(PathBuf::from)
            .ok_or(Problem::Cli)?;
        #[cfg(not(windows))]
        let cwd = PathBuf::from("/");
        let mut child = cli_command(home)
            .current_dir(&cwd)
            .args([
                "--server",
                "--stdio",
                "--log-level",
                "none",
                "--no-auto-update",
                "--disable-client-telemetry",
                "--no-custom-instructions",
                "--disable-builtin-mcps",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| Problem::Cli)?;
        let reader = child.stdout.take().ok_or(Problem::Cli)?;
        let writer = child.stdin.take().ok_or(Problem::Cli)?;
        let client =
            Client::from_streams(ClientMode::Empty, reader, writer, cwd).map_err(failure)?;
        Ok((client, Program::Installed(child.into())))
    }

    async fn start(home: Option<PrivateScratch>, jobs: Workloads) -> Call<Self> {
        let dir = home.as_ref().map(PrivateScratch::path);
        #[cfg(not(test))]
        let (client, program) = Self::launch(dir)?;
        // No test reaches the installed CLI by accident.
        #[cfg(test)]
        let (client, program) = tests::launch(dir)?;
        let usage = match &program {
            Program::Installed(child) => child.id().and_then(|pid| {
                let owner = MachineOwner::Provider {
                    provider: ProviderId::Copilot,
                };
                jobs.track_child(owner, pid)
            }),
            #[cfg(test)]
            Program::StandIn(_) => None,
        };
        client
            .verify_protocol_version()
            .await
            .map_err(|_| Problem::Cli)?;
        Ok(Self {
            client,
            program,
            _usage: usage,
            home,
        })
    }

    async fn into_home(mut self) -> Call<Option<PrivateScratch>> {
        if self.home.is_some() {
            self.program.kill().await?;
        }
        Ok(self.home.take())
    }

    /// Ends the CLI and leaves nothing of the conversation on the disk, or says so.
    async fn end(self, id: &str) -> Call<()> {
        let deleted = Self::delete(&self.client, id).await;
        match self.into_home().await? {
            // The conversation was in there too.
            Some(home) => home.close().map_err(|_| Problem::Scratch),
            None => deleted,
        }
    }

    async fn delete(client: &Client, id: &str) -> Call<()> {
        let call = |method| {
            let params = json!({"sessionId": id});
            timeout(END_TIMEOUT, client.call(method, Some(params)))
        };
        // Delete it even if the CLI won't let go of it first.
        let _ = call("session.detach").await;
        match call("session.delete").await {
            Ok(Ok(reply)) if reply["success"] != false => Ok(()),
            _ => Err(Problem::Undeleted),
        }
    }

    async fn signed_in(&self) -> Call<Option<Access>> {
        let info = self.client.get_auth_status().await.map_err(failure)?;
        if !info.is_authenticated {
            return Ok(None);
        }
        let login = info.login.ok_or(Problem::SignIn)?;
        // account.list is credential-free. Never request tokens from the CLI.
        let accounts = self.client.rpc().account().list().await.map_err(failure)?;
        let selected = accounts
            .into_iter()
            .find(|a| a.kind == AccountKind::GitHub && a.login == login)
            .ok_or(Problem::SignIn)?;
        identity(selected, None).map(Some)
    }

    async fn finish_login(self, mut next: AccountAuthenticateAdvanceRequest) -> Call<Access> {
        let auth = self.client.rpc().account().authenticate();
        let mut step = auth.advance(next.clone()).await.map_err(failure)?;
        if matches!(step, AccountAuthenticateStep::PlaintextConsentRequired(_)) {
            // Only this flow's verified tmpfs home can receive an unsealed
            // login. Never authorize a write to an existing desktop profile.
            if self.home.is_none() {
                return Err(Problem::SignIn);
            }
            next.allow_plaintext = Some(true);
            step = auth.advance(next).await.map_err(failure)?;
        }
        let AccountAuthenticateStep::Completed(done) = step else {
            return Err(Problem::SignIn);
        };
        let profile = self.into_home().await?.map(Profile::collect).transpose()?;
        identity(done.account, profile)
    }
}

fn identity(account: Account, profile: Option<Profile>) -> Call<Access> {
    if account.kind != AccountKind::GitHub
        || !account.supports_inference
        || account.account_id.is_empty()
        || account.login.is_empty()
    {
        return Err(Problem::SignIn);
    }
    Ok(Access::Copilot(Identity {
        id: account.account_id,
        login: account.login,
        profile,
    }))
}

fn config(instructions: &str) -> CreateSessionOptions {
    let model = model(ProviderId::Copilot);
    CreateSessionOptions::default()
        .with_client_name("AkashOS")
        .with_model(model)
        .with_policy(|p| p.with_allowed_models([model]))
        .with_inference(|i| i.with_reasoning_effort("low"))
        .with_enable_config_discovery(false)
        .with_tools(|t| t.with_available_tools(Vec::<String>::new()))
        .with_system_message(
            SystemMessageConfig::new()
                .with_mode("replace")
                .with_content(instructions),
        )
        .with_permissions(|p| p.with_on_request(Arc::new(DenyAllHandler)))
}

pub(super) enum Connection {
    Ready(Access),
    Waiting(Pending),
}

pub(super) struct Pending {
    pub state: ProviderState,
    pub task: JoinHandle<Call<Record>>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(super) async fn connect(kernel: SharedKernel) -> Call<Connection> {
    let home = fresh_home(kernel.as_ref())?;
    let runtime = Runtime::start(home, kernel.workloads()).await?;
    if runtime.home.is_none()
        && let Some(access) = runtime.signed_in().await?
    {
        return Ok(Connection::Ready(access));
    }
    let auth = runtime.client.rpc().account().authenticate();
    let begin = AccountAuthenticateBeginRequest::GitHub(AccountAuthenticateBeginRequestGitHub {
        method: Some(AuthenticateMethod::DeviceCode),
        ..Default::default()
    });
    let flow = auth.begin(begin).await.map_err(failure)?;
    let next = AccountAuthenticateAdvanceRequest {
        flow_id: flow.flow_id,
        allow_plaintext: None,
    };
    let step = auth.advance(next.clone()).await.map_err(failure)?;
    let AccountAuthenticateStep::DeviceCode(challenge) = step else {
        return Err(Problem::SignIn);
    };
    if challenge.verification_uri != "https://github.com/login/device"
        || !(1..=1800).contains(&challenge.expires_in)
        || !(4..=16).contains(&challenge.user_code.len())
        || !challenge
            .user_code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(Problem::SignIn);
    }
    let state = ProviderState::AwaitingSignIn {
        url: challenge.verification_uri,
        code: Some(challenge.user_code),
        expires_ms: kernel.now_ms().saturating_add(challenge.expires_in * 1000),
    };
    let wait = Duration::from_secs(challenge.expires_in as u64);
    let task = tokio::spawn(async move {
        let access = timeout(wait, runtime.finish_login(next))
            .await
            .map_err(|_| Problem::Timeout)??;
        access.protect(kernel.as_ref(), ProviderId::Copilot)
    });
    Ok(Connection::Waiting(Pending { state, task }))
}

pub(super) async fn complete(
    kernel: &dyn Kernel,
    account: &Identity,
    system: &str,
    input: &str,
) -> Call<String> {
    let input = input.to_owned();
    let ask = |session: Arc<Session>| async move {
        let reply = session.send_and_wait(input).await;
        let event = reply.map_err(failure)?.ok_or(Problem::InvalidOutput)?;
        event.data["content"]
            .as_str()
            .map(str::to_owned)
            .ok_or(Problem::InvalidOutput)
    };
    converse(kernel, account, config(system), None, ask).await
}

/// Holds one conversation on the person's sign-in.
async fn converse<T, E, F>(
    kernel: &dyn Kernel,
    account: &Identity,
    config: CreateSessionOptions,
    run: Option<Desk>,
    talk: impl FnOnce(Arc<Session>) -> F + Send + 'static,
) -> Result<T, E>
where
    T: Send + 'static,
    E: From<Problem> + Send + 'static,
    F: Future<Output = Result<T, E>> + Send,
{
    let home = account.home(kernel)?;
    let account = account.id.clone();
    let talk = |session: Arc<Session>| async move {
        select(&session, account).await?;
        talk(session).await
    };
    hold(kernel, home, config, run, talk).await
}

/// Deletes the conversation however it ends. If that fails, a run is told so even when it
/// is over, and anything else fails with it.
async fn hold<T, E, F>(
    kernel: &dyn Kernel,
    home: Option<PrivateScratch>,
    config: CreateSessionOptions,
    run: Option<Desk>,
    talk: impl FnOnce(Arc<Session>) -> F + Send + 'static,
) -> Result<T, E>
where
    T: Send + 'static,
    E: From<Problem> + Send + 'static,
    F: Future<Output = Result<T, E>> + Send,
{
    let turn = Turn {
        id: session_id(kernel)?,
        config,
        run,
    };
    // A task of its own: a request that nobody waits for any more still has a
    // conversation to delete.
    let (mut reply, answer) = oneshot::channel();
    let jobs = kernel.workloads();
    tokio::spawn(async move {
        let result = turn.run(home, jobs, reply.closed(), talk).await;
        let _ = reply.send(result);
    });
    answer.await.map_err(|_| Problem::Cli)?
}

fn session_id(kernel: &dyn Kernel) -> Call<String> {
    Ok(uuid::Builder::from_random_bytes(random(kernel)?)
        .into_uuid()
        .to_string())
}

// The CLI keeps a conversation on the disk until it is told to delete it.
struct Turn {
    id: String,
    config: CreateSessionOptions,
    run: Option<Desk>,
}

impl Turn {
    fn patience(&self) -> Duration {
        match self.run {
            Some(_) => START_TIMEOUT,
            None => TURN_TIMEOUT,
        }
    }

    async fn run<T, E: From<Problem>, F: Future<Output = Result<T, E>>>(
        self,
        home: Option<PrivateScratch>,
        jobs: Workloads,
        dropped: impl Future<Output = ()>,
        talk: impl FnOnce(Arc<Session>) -> F,
    ) -> Result<T, E> {
        let mut dropped = pin!(dropped);
        let runtime = tokio::select! {
            biased;
            _ = &mut dropped => return Err(Problem::Timeout.into()),
            runtime = timeout(self.patience(), Runtime::start(home, jobs)) => {
                runtime.map_err(|_| Problem::Timeout)??
            }
        };
        let (id, run) = (self.id.clone(), self.run.clone());
        let answer = self.talk(&runtime.client, dropped, talk).await;
        let mut ended = runtime.end(&id).await;
        if let (Err(Problem::Undeleted | Problem::Scratch), Some(run)) = (ended, run) {
            run.note(
                "The conversation with Copilot could not be deleted. It is still on this computer.",
            )
            .await;
            ended = Ok(());
        }
        let answer = answer?;
        ended?;
        Ok(answer)
    }

    async fn talk<T, E: From<Problem>, F: Future<Output = Result<T, E>>>(
        self,
        client: &Client,
        dropped: Pin<&mut impl Future<Output = ()>>,
        talk: impl FnOnce(Arc<Session>) -> F,
    ) -> Result<T, E> {
        // Not cut short: a conversation must exist before it can be deleted.
        let patience = self.patience();
        let create = client.create_session(self.config.with_session_id(self.id));
        let session = timeout(patience, create)
            .await
            .map_err(|_| Problem::Timeout)?
            .map_err(failure)?;
        let session = Arc::new(session);
        tokio::select! {
            biased;
            _ = dropped => {
                // Or the CLI could still be writing to what is deleted next.
                let _ = timeout(END_TIMEOUT, session.abort()).await;
                Err(Problem::Timeout.into())
            }
            answer = talk(session.clone()) => answer,
        }
    }
}

/// Device authorization saves the account but does not activate it. Selects only the
/// saved identity, for this session, without changing CLI defaults.
async fn select(session: &Session, account: String) -> Call<()> {
    let accounts = session.rpc().account();
    let active = accounts.get_active().await.map_err(failure)?;
    if !active.is_some_and(|a| a.account_id == account) {
        let account = AccountSetActiveRequest {
            account_id: account,
        };
        accounts
            .set_active(account)
            .await
            .map_err(|_| Problem::SignIn)?;
    }
    Ok(())
}

fn failure(error: Error) -> Problem {
    if let Some(problem) = error.rpc_data().and_then(report) {
        return problem;
    }
    match error.kind() {
        ErrorKind::Session(SessionErrorKind::Timeout(_)) => Problem::Timeout,
        ErrorKind::Io
        | ErrorKind::Protocol(_)
        | ErrorKind::Session(SessionErrorKind::EventLoopClosed) => Problem::Offline,
        ErrorKind::Rpc { code: 429 } => Problem::RateLimit,
        _ => Problem::Rejected,
    }
}

fn report(data: &serde_json::Value) -> Option<Problem> {
    match (data["statusCode"].as_u64(), data["errorType"].as_str()) {
        (Some(429), _) | (_, Some("rate_limit")) => Some(Problem::RateLimit),
        (Some(408 | 504), _) => Some(Problem::Timeout),
        (Some(500..=599), _) => Some(Problem::Outage),
        (_, Some("network")) => Some(Problem::Offline),
        (_, Some("authentication")) => Some(Problem::SignIn),
        _ => None,
    }
}

/// For the live tests only: from here on, this test uses the installed CLI.
#[cfg(test)]
pub(super) async fn existing_account() -> Call<Access> {
    tests::use_installed();
    Runtime::start(None, Workloads::default())
        .await?
        .signed_in()
        .await?
        .ok_or(Problem::SignIn)
}

#[test]
fn scratch_commands_have_no_route_to_the_desktop_session() {
    let dir = Path::new("private-home");
    let command = cli_command(Some(dir));
    let vars: std::collections::HashMap<_, _> = command.as_std().get_envs().collect();
    for name in ["COPILOT_HOME", "HOME", "TMPDIR", "XDG_RUNTIME_DIR"] {
        assert_eq!(vars[std::ffi::OsStr::new(name)], Some(dir.as_os_str()));
    }
    for name in ["DBUS_SESSION_BUS_ADDRESS", "USERPROFILE", "APPDATA"] {
        assert!(!vars.contains_key(std::ffi::OsStr::new(name)));
    }
}
