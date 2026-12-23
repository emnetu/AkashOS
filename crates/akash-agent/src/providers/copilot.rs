use std::{env, path::PathBuf, process::Stdio, sync::Arc, time::Duration};

use akash_kernel::{Kernel, KernelError, PrivateScratch, SharedKernel};
use akash_proto::{ProviderId, ProviderState};
use copilot_sdk::{
    Client, ClientMode, CreateSessionOptions, Error, ErrorKind, SessionErrorKind,
    SystemMessageConfig,
    handler::DenyAllHandler,
    rpc::{
        Account, AccountAuthenticateAdvanceRequest, AccountAuthenticateBeginRequest,
        AccountAuthenticateBeginRequestGitHub, AccountAuthenticateStep, AccountKind,
        AccountSetActiveRequest, AuthenticateMethod,
    },
};
use tokio::{
    process::{Child, Command},
    task::JoinHandle,
    time::timeout,
};
use zeroize::Zeroizing;

use super::{
    Call, Problem, model,
    vault::{Access, Identity, Profile, Record},
};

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

// Use the installed CLI over the SDK's stream transport. Each request owns its
// child; cancelling or timing out drops it along with the in-flight session.
struct Runtime {
    client: Client,
    child: Child,
    home: Option<PrivateScratch>,
}

impl Runtime {
    async fn start(home: Option<PrivateScratch>) -> Call<Self> {
        // Never launch in the user's project or inherit unrelated service secrets.
        #[cfg(windows)]
        let cwd = env::var_os("SystemRoot")
            .map(PathBuf::from)
            .ok_or(Problem::Cli)?;
        #[cfg(not(windows))]
        let cwd = PathBuf::from("/");
        let runtime_env = [
            "PATH",
            "SystemRoot",
            "LOCALAPPDATA",
            "APPDATA",
            "USERPROFILE",
            "HOME",
            "TMPDIR",
            "TEMP",
            "TMP",
            "LANG",
            "XDG_CONFIG_HOME",
            "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS",
        ];
        let mut command = Command::new("copilot");
        command.current_dir(&cwd).env_clear().envs(
            runtime_env
                .into_iter()
                .filter_map(|k| env::var_os(k).map(|v| (k, v))),
        );
        if let Some(home) = &home {
            let dir = home.path();
            command
                .env("COPILOT_HOME", dir)
                .env("COPILOT_CACHE_HOME", dir.join("cache"))
                .env("HOME", dir)
                .env("TMPDIR", dir)
                .env("TMP", dir)
                .env("TEMP", dir)
                .env("XDG_CONFIG_HOME", dir)
                .env("XDG_STATE_HOME", dir)
                .env("XDG_CACHE_HOME", dir.join("cache"));
        }
        let mut child = command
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
        client
            .verify_protocol_version()
            .await
            .map_err(|_| Problem::Cli)?;
        Ok(Self {
            client,
            child,
            home,
        })
    }

    async fn into_home(mut self) -> Call<Option<PrivateScratch>> {
        if self.home.is_some() {
            self.child.kill().await.map_err(|_| Problem::Cli)?;
        }
        Ok(self.home.take())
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
    let home = match PrivateScratch::new(kernel.as_ref()) {
        Ok(dir) => Some(dir),
        Err(KernelError::ScratchUnavailable)
            if !matches!(kernel.info().vessel.as_str(), "docker" | "qemu") =>
        {
            None
        }
        Err(_) => return Err(Problem::Scratch),
    };
    let runtime = Runtime::start(home).await?;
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
    let home = account
        .profile
        .as_ref()
        .map(|profile| profile.restore(kernel))
        .transpose()?;
    let runtime = Runtime::start(home).await?;
    let session = runtime
        .client
        .create_session(config(system))
        .await
        .map_err(failure)?;
    // Device authorization saves the account but does not activate it. Select
    // only the saved identity, for this session, without changing CLI defaults.
    let accounts = session.rpc().account();
    let active = accounts.get_active().await.map_err(failure)?;
    if !active.is_some_and(|a| a.account_id == account.id) {
        accounts
            .set_active(AccountSetActiveRequest {
                account_id: account.id.clone(),
            })
            .await
            .map_err(|_| Problem::SignIn)?;
    }
    let reply = session.send_and_wait(input.to_owned()).await;
    session.disconnect().await.map_err(failure)?;
    runtime
        .client
        .delete_session(session.id())
        .await
        .map_err(failure)?;
    if let Some(home) = runtime.into_home().await? {
        home.close().map_err(|_| Problem::Scratch)?;
    }
    let event = reply.map_err(failure)?.ok_or(Problem::InvalidOutput)?;
    event.data["content"]
        .as_str()
        .map(str::to_owned)
        .ok_or(Problem::InvalidOutput)
}

fn failure(error: Error) -> Problem {
    if let Some(data) = error.rpc_data() {
        match (data["statusCode"].as_u64(), data["errorType"].as_str()) {
            (Some(429), _) | (_, Some("rate_limit")) => return Problem::RateLimit,
            (Some(408 | 504), _) => return Problem::Timeout,
            (Some(500..=599), _) => return Problem::Outage,
            (_, Some("network")) => return Problem::Offline,
            (_, Some("authentication")) => return Problem::SignIn,
            _ => {}
        }
    }
    match error.kind() {
        ErrorKind::Session(SessionErrorKind::Timeout(_)) => Problem::Timeout,
        ErrorKind::Io | ErrorKind::Protocol(_) => Problem::Offline,
        ErrorKind::Rpc { code: 429 } => Problem::RateLimit,
        _ => Problem::Rejected,
    }
}

#[cfg(test)]
pub(super) async fn existing_account() -> Call<Access> {
    Runtime::start(None)
        .await?
        .signed_in()
        .await?
        .ok_or(Problem::SignIn)
}
