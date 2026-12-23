//! OpenAI's public-client flow for a locally hosted open-source app.
//! The browser sees an authorization URL, never a verifier or token.

use std::{num::NonZeroU16, time::Duration};

use akash_fs::AkashFs;
use akash_kernel::Kernel;
use akash_proto::{ProviderId, ProviderState};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{StatusCode, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::time::{sleep, timeout};
use zeroize::Zeroizing;

use super::{
    Access, Agent, Api, CONNECT_TIMEOUT, Call, Problem,
    api::{body_bytes, check_status, transport},
    vault::readable,
};

mod identity;
mod responses;
#[cfg(test)]
mod tests;

const GPT: ProviderId = ProviderId::Gpt;
const ISSUER: &str = "https://auth.openai.com";
const RESOURCE: &str = "https://api.openai.com/v1";
const DYNAMIC: &str = "dynamic_agent_client";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const SIGN_IN_MS: i64 = 10 * 60 * 1_000;

#[derive(Serialize, Deserialize)]
pub(super) struct Registration {
    host_id: String,
    binding: Option<Binding>,
}

#[derive(Serialize, Deserialize)]
struct Binding {
    client_id: String,
    subject: String,
}

struct Attempt {
    registration: Registration,
    port: NonZeroU16,
    redirect: String,
    state: String,
    nonce: String,
    verifier: Zeroizing<String>,
    url: String,
    expires_ms: i64,
    deadline_us: u64,
}

#[derive(Default)]
pub(super) struct Login {
    pending: Option<Attempt>,
    failure: Option<Problem>,
    next: Next,
}

// Recovery applies only to the next explicit sign-in, never to the stored
// binding. Only a verified identity can replace that binding.
#[derive(Default)]
enum Next {
    #[default]
    Saved,
    Consent,
    Register,
    RetryCode(String),
}

#[derive(Deserialize)]
struct Callback {
    state: String,
    code: Option<Zeroizing<String>>,
    client_id: Option<String>,
    error: Option<String>,
    iss: Option<String>,
}

pub(super) fn random<const N: usize>(kernel: &dyn Kernel) -> Call<[u8; N]> {
    let mut bytes = [0; N];
    kernel
        .fill_random(&mut bytes)
        .map_err(|_| Problem::Storage)?;
    Ok(bytes)
}

impl Login {
    fn client<'a>(&'a self, registration: &'a Registration) -> Option<&'a str> {
        match &self.next {
            Next::Register => None,
            Next::RetryCode(client) => Some(client),
            Next::Saved | Next::Consent => registration
                .binding
                .as_ref()
                .map(|binding| binding.client_id.as_str()),
        }
    }

    pub(super) fn start(&mut self, agent: &Agent, port: NonZeroU16) -> Call<ProviderState> {
        let kernel = agent.kernel.as_ref();
        if readable(Access::load(&agent.fs, kernel, GPT))?.is_some() {
            return Err(Problem::DisconnectFirst);
        }
        let registration = match readable(Registration::load(&agent.fs, kernel))? {
            Some(host) => host,
            None => {
                let uuid = uuid::Builder::from_random_bytes(random(kernel)?).into_uuid();
                let host = Registration {
                    host_id: uuid.urn().to_string(),
                    binding: None,
                };
                host.save(&agent.fs, kernel)?;
                host
            }
        };
        let state = URL_SAFE_NO_PAD.encode(random::<32>(kernel)?);
        let nonce = URL_SAFE_NO_PAD.encode(random::<32>(kernel)?);
        let verifier = Zeroizing::new(URL_SAFE_NO_PAD.encode(random::<32>(kernel)?));
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let redirect = format!("http://127.0.0.1:{port}/auth/callback");
        let mut url = Url::parse("https://auth.openai.com/api/accounts/authorize")
            .map_err(|_| Problem::Authorization)?;
        url.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("ext_agent_host_id", &registration.host_id),
            ("redirect_uri", &redirect),
            ("resource", RESOURCE),
            ("scope", SCOPES),
            ("state", &state),
            ("nonce", &nonce),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
        ]);
        if let Some(client) = self.client(&registration) {
            url.query_pairs_mut().append_pair("client_id", client);
            if matches!(self.next, Next::Consent) {
                url.query_pairs_mut().append_pair("prompt", "consent");
            }
        } else {
            url.query_pairs_mut()
                .extend_pairs([("client_id", DYNAMIC), ("agent_name_hint", "AkashOS")]);
        }
        let attempt = Attempt {
            registration,
            port,
            redirect,
            state,
            nonce,
            verifier,
            url: url.into(),
            expires_ms: kernel.now_ms().saturating_add(SIGN_IN_MS),
            deadline_us: kernel.uptime_us().saturating_add(SIGN_IN_MS as u64 * 1_000),
        };
        let status = attempt.status();
        self.pending = Some(attempt);
        self.failure = None;
        Ok(status)
    }

    pub(super) fn status(&mut self, kernel: &dyn Kernel) -> Call<Option<ProviderState>> {
        if self
            .pending
            .as_ref()
            .is_some_and(|p| kernel.now_ms() >= p.expires_ms || kernel.uptime_us() >= p.deadline_us)
        {
            self.pending = None;
            self.failure = Some(Problem::Authorization);
        }
        match self.failure {
            Some(error) => Err(error),
            None => Ok(self.pending.as_ref().map(Attempt::status)),
        }
    }
}

impl Attempt {
    fn status(&self) -> ProviderState {
        ProviderState::AwaitingSignIn {
            url: self.url.clone(),
            code: None,
            expires_ms: self.expires_ms,
        }
    }

    // `issued` holds on to the tokens for the caller, who revokes them unless
    // this succeeds in time.
    async fn exchange(
        mut self,
        agent: &Agent,
        login: &mut Login,
        callback: Callback,
        issued: &mut Option<(String, Tokens)>,
    ) -> Call<()> {
        if callback.iss.as_deref().is_some_and(|iss| iss != ISSUER) {
            return Err(Problem::Authorization);
        }
        if callback.error.is_some() {
            return Err(Problem::Permission);
        }
        let code = callback
            .code
            .filter(|s| !s.is_empty())
            .ok_or(Problem::Authorization)?;
        let client = match login.client(&self.registration) {
            Some(saved) => {
                if callback.client_id.is_some_and(|id| id != saved) {
                    return Err(Problem::Authorization);
                }
                saved.to_owned()
            }
            None => callback
                .client_id
                .filter(|id| {
                    id != DYNAMIC
                        && self
                            .registration
                            .binding
                            .as_ref()
                            .is_none_or(|saved| *id != saved.client_id)
                        && (1..=256).contains(&id.len())
                        && id
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
                })
                .ok_or(Problem::Authorization)?,
        };
        let api = &agent.providers.api;
        let kernel = agent.kernel.as_ref();
        let tokens = match api
            .tokens(&[
                ("grant_type", "authorization_code"),
                ("client_id", &client),
                ("code", &code),
                ("code_verifier", &self.verifier),
                ("redirect_uri", &self.redirect),
                ("resource", RESOURCE),
            ])
            .await
        {
            Err(Problem::Expired) => {
                login.next = Next::RetryCode(client);
                return Err(Problem::Authorization);
            }
            result => result?,
        };
        *issued = Some((client.clone(), tokens.clone()));
        let expires_ms = tokens.expires_ms(kernel)?;
        let id_token = tokens.id_token.as_ref().ok_or(Problem::Authorization)?;
        let id = api
            .identity(kernel, id_token, &client, &self.nonce, false)
            .await?;
        if self
            .registration
            .binding
            .as_ref()
            .is_some_and(|saved| saved.client_id == client && saved.subject != id.sub)
        {
            login.next = Next::Register;
            return Err(Problem::OtherAccount);
        }
        self.registration.binding = Some(Binding {
            client_id: client.clone(),
            subject: id.sub.clone(),
        });
        self.registration.save(&agent.fs, kernel)?;
        if !tokens.granted() {
            login.next = Next::Consent;
            return Err(Problem::Permission);
        }
        login.next = Next::Saved;
        let model = api.plan_model(&tokens).await?;
        let account = id.account().filter(|s| !tokens.echoed_by(s));
        let session = Session {
            client_id: client,
            subject: id.sub,
            account,
            nonce: self.nonce,
            model,
            expires_ms,
            tokens,
        };
        session.save(&agent.fs, kernel)
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Session {
    client_id: String,
    subject: String,
    pub(super) account: Option<String>,
    nonce: String,
    pub(super) model: String,
    // Zero while refreshed tokens still have to be checked.
    expires_ms: i64,
    tokens: Tokens,
}

// An answer that leaves something out is refused later, by `expires_ms` or
// `granted`, when its tokens can still be revoked.
#[derive(Clone, Serialize, Deserialize)]
struct Tokens {
    access_token: Zeroizing<String>,
    #[serde(default)]
    refresh_token: Zeroizing<String>,
    id_token: Option<Zeroizing<String>>,
    #[serde(default)]
    token_type: String,
    #[serde(default)]
    expires_in: u32,
    earliest_refresh_at: Option<i64>,
    scope: Option<String>,
}

impl Tokens {
    fn granted(&self) -> bool {
        let scopes = self.scope.as_deref().unwrap_or_default();
        !self.refresh_token.is_empty()
            && [
                "openid",
                "offline_access",
                "resource.invoke",
                "chatgpt.tokens.use.direct",
            ]
            .iter()
            .all(|want| scopes.split_ascii_whitespace().any(|s| s == *want))
    }

    fn expires_ms(&self, kernel: &dyn Kernel) -> Call<i64> {
        if !self.token_type.eq_ignore_ascii_case("Bearer")
            || self.access_token.is_empty()
            || !self.access_token.bytes().all(|b| b.is_ascii_graphic())
            || !(1..=86_400).contains(&self.expires_in)
        {
            return Err(Problem::Authorization);
        }
        Ok(kernel
            .now_ms()
            .saturating_add(i64::from(self.expires_in) * 1_000))
    }

    fn echoed_by(&self, text: &str) -> bool {
        text.contains(self.access_token.as_str())
            || text.contains(self.refresh_token.as_str())
            || self
                .id_token
                .as_ref()
                .is_some_and(|token| text.contains(token.as_str()))
    }
}

impl Session {
    pub(super) fn echoed_by(&self, text: &str) -> bool {
        self.tokens.echoed_by(text)
    }

    fn due(&self, now: i64) -> bool {
        now >= self.expires_ms
            || (now.saturating_add(60_000) >= self.expires_ms
                && self
                    .tokens
                    .earliest_refresh_at
                    .is_none_or(|at| now >= at.saturating_mul(1_000)))
    }

    // The old refresh token is spent once the answer is here. Save the new one
    // before anything else can fail, and check it afterwards.
    async fn renew(&mut self, api: &Api, fs: &AkashFs, kernel: &dyn Kernel) -> Call<()> {
        let mut tokens = api
            .tokens(&[
                ("grant_type", "refresh_token"),
                ("client_id", &self.client_id),
                ("refresh_token", &self.tokens.refresh_token),
                ("resource", RESOURCE),
            ])
            .await?;
        // Nothing new to check about who this is.
        let known = tokens.id_token.is_none() && self.expires_ms != 0;
        let old = &mut self.tokens;
        if tokens.refresh_token.is_empty() {
            tokens.refresh_token = std::mem::take(&mut old.refresh_token);
        }
        tokens.id_token = tokens.id_token.or_else(|| old.id_token.take());
        tokens.scope = tokens.scope.or_else(|| old.scope.take());
        self.tokens = tokens;
        self.expires_ms = 0;
        self.save(fs, kernel)?;

        let expires_ms = self.tokens.expires_ms(kernel)?;
        if !known {
            let Some(id_token) = &self.tokens.id_token else {
                return Err(Problem::Authorization);
            };
            let id = api
                .identity(kernel, id_token, &self.client_id, &self.nonce, true)
                .await?;
            if id.sub != self.subject {
                return Err(Problem::Authorization);
            }
        }
        if !self.tokens.granted() {
            return Err(Problem::Permission);
        }
        self.expires_ms = expires_ms;
        self.save(fs, kernel)
    }
}

impl Api {
    // Fixed OpenID discovery endpoints. Never follow a URL supplied by a
    // callback or token. API-key test hooks do not redirect real OAuth traffic.
    fn auth_url(&self, path: &str) -> String {
        #[cfg(test)]
        if let Some(origin) = self.endpoint.as_deref().and_then(|s| s.strip_suffix("/v1")) {
            return format!("{origin}{path}");
        }
        format!("{ISSUER}{path}")
    }

    fn plan_url(&self, path: &str) -> String {
        #[cfg(test)]
        if let Some(base) = &self.endpoint {
            return format!("{base}{path}");
        }
        format!("{RESOURCE}{path}")
    }

    async fn tokens(&self, form: &[(&str, &str)]) -> Call<Tokens> {
        let response = self
            .client
            .post(self.auth_url("/api/accounts/oauth/token"))
            .form(form)
            .send()
            .await
            .map_err(transport)?;
        let status = response.status();
        let bytes = body_bytes(response).await?;
        if !status.is_success() {
            if matches!(status, StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED)
                && let Ok(body) = serde_json::from_slice::<serde_json::Value>(&bytes)
                && let Some(error) = body["error"]
                    .as_str()
                    .or_else(|| body["error"]["code"].as_str())
                && matches!(
                    error,
                    "invalid_grant"
                        | "invalid_refresh_token"
                        | "token_expired"
                        | "refresh_token_expired"
                        | "refresh_token_invalidated"
                        | "refresh_token_reused"
                )
            {
                return Err(Problem::Expired);
            }
            check_status(status)?;
        }
        serde_json::from_slice(&bytes).map_err(|_| Problem::Authorization)
    }

    async fn revoke(&self, client: &str, tokens: &Tokens) -> Call<()> {
        let (token, hint) = if tokens.refresh_token.is_empty() {
            (&tokens.access_token, "access_token")
        } else {
            (&tokens.refresh_token, "refresh_token")
        };
        for attempt in 0..2 {
            let request = self
                .client
                .post(self.auth_url("/api/accounts/oauth/revoke"))
                .timeout(Duration::from_secs(4))
                .form(&[
                    ("token", token.as_str()),
                    ("token_type_hint", hint),
                    ("client_id", client),
                ]);
            match request.send().await {
                Ok(r) if r.status() == StatusCode::OK => return Ok(()),
                Ok(r) if !r.status().is_server_error() => break,
                _ if attempt == 0 => sleep(Duration::from_millis(200)).await,
                _ => break,
            }
        }
        Err(Problem::Revocation)
    }
}

impl Agent {
    /// Called only on the service's guarded loopback return path. An unknown
    /// state cannot cancel the real attempt; a matching one is used once.
    pub async fn finish_sign_in(&self, port: NonZeroU16, query: &str) -> crate::Result<()> {
        if query.len() > 8192 {
            return Err(Problem::Authorization.into());
        }
        let callback: Callback =
            serde_urlencoded::from_str(query).map_err(|_| Problem::Authorization)?;
        let mut login = self.providers.gpt.lock().await;
        login.status(self.kernel.as_ref())?;
        if !login
            .pending
            .as_ref()
            .is_some_and(|p| p.port == port && p.state == callback.state)
        {
            return Err(Problem::Authorization.into());
        }
        let attempt = login.pending.take().ok_or(Problem::Authorization)?;
        let mut issued = None;
        let result = timeout(
            CONNECT_TIMEOUT,
            attempt.exchange(self, &mut login, callback, &mut issued),
        )
        .await
        .unwrap_or(Err(Problem::Timeout));
        login.failure = result.err();
        drop(login);
        if let (Err(_), Some((client, tokens))) = (result, issued) {
            let _ = self.providers.api.revoke(&client, &tokens).await;
        }
        Ok(result?)
    }

    pub(super) async fn gpt_access(&self) -> Call<Access> {
        let mut login = self.providers.gpt.clone().lock_owned().await;
        if login.status(self.kernel.as_ref())?.is_some() {
            return Err(Problem::Missing);
        }
        let access = Access::load(&self.fs, self.kernel.as_ref(), GPT)?.ok_or(Problem::Missing)?;
        let Access::ChatGpt(mut session) = access else {
            return Ok(access);
        };
        if !session.due(self.kernel.now_ms()) {
            return Ok(Access::ChatGpt(session));
        }
        // Finish a rotation even if the window disappears. A second request,
        // sign-out or reconnect waits until the outcome is saved.
        let (api, fs, kernel) = (
            self.providers.api.clone(),
            self.fs.clone(),
            self.kernel.clone(),
        );
        tokio::spawn(async move {
            let result = timeout(CONNECT_TIMEOUT, session.renew(&api, &fs, kernel.as_ref()))
                .await
                .unwrap_or(Err(Problem::Timeout));
            // Any other problem may pass, so the saved session stays.
            if let Err(
                error @ (Problem::Expired
                | Problem::Permission
                | Problem::Authorization
                | Problem::Storage),
            ) = result
            {
                login.failure = Some(error);
                if matches!(error, Problem::Permission) {
                    login.next = Next::Consent;
                }
                let removed = Access::remove(&fs, GPT);
                drop(login);
                // An expired grant has already ended.
                if !matches!(error, Problem::Expired) {
                    let _ = api.revoke(&session.client_id, &session.tokens).await;
                }
                removed?;
            }
            result?;
            Ok(Access::ChatGpt(session))
        })
        .await
        .map_err(|_| Problem::Storage)?
    }

    pub(super) async fn disconnect_gpt(&self) -> Call<()> {
        let mut login = self.providers.gpt.lock().await;
        self.providers.signed_out.of(GPT).notify_waiters();
        *login = Login::default();
        let result = match Access::load(&self.fs, self.kernel.as_ref(), GPT) {
            Ok(Some(Access::ChatGpt(session))) => {
                let api = &self.providers.api;
                api.revoke(&session.client_id, &session.tokens).await
            }
            Ok(_) => Ok(()),
            Err(_) => Err(Problem::Revocation),
        };
        Access::remove(&self.fs, GPT)?;
        result
    }
}
