use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
};

use akash_fs::AkashFs;
use akash_kernel::{KernelError, KernelInfo, MemoryKernel, Volume};
use akash_proto::{AgentEvent, Connect, ConnectMethod, NoticeReason, Provenance, ProviderStatus};
use axum::{
    Form, Json, Router,
    body::Body,
    extract::State,
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use rand_chacha::{ChaCha20Rng, rand_core::SeedableRng};
use rsa::{RsaPrivateKey, pkcs1::EncodeRsaPrivateKey, traits::PublicKeyParts};
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    sync::{Notify, mpsc},
    task::JoinHandle,
};

use super::*;
use crate::providers::tests::{Logs, drill, generated_input, mail};

const NOW: i64 = 1_798_000_000_000;
const PORT: NonZeroU16 = NonZeroU16::new(7802).unwrap();

fn open(kernel: Arc<MemoryKernel>) -> Agent {
    let fs = Arc::new(AkashFs::open(kernel.clone()).unwrap());
    Agent::new(fs, kernel).unwrap()
}

async fn start(agent: &Agent) -> HashMap<String, String> {
    let status = agent
        .connect_at(GPT, Connect::SignIn, Some(PORT))
        .await
        .unwrap();
    assert_eq!(
        status.methods,
        [ConnectMethod::SignIn, ConnectMethod::ApiKey]
    );
    let ProviderState::AwaitingSignIn {
        url,
        code: None,
        expires_ms,
    } = status.state
    else {
        panic!("Expected ChatGPT authorization")
    };
    assert!(expires_ms > agent.kernel.now_ms());
    let url = Url::parse(&url).unwrap();
    assert_eq!(url.origin().ascii_serialization(), ISSUER);
    assert_eq!(url.path(), "/api/accounts/authorize");
    let pairs: HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!(pairs["redirect_uri"], "http://127.0.0.1:7802/auth/callback");
    assert_eq!(pairs["code_challenge_method"], "S256");
    assert_eq!(pairs["resource"], RESOURCE);
    assert!(
        pairs["scope"]
            .split_whitespace()
            .any(|s| s == "chatgpt.tokens.use.direct")
    );
    for secret in [
        "client_secret",
        "code_verifier",
        "id_token_hint",
        "refresh_token",
        "access_token",
    ] {
        assert!(!pairs.contains_key(secret));
    }
    pairs
}

async fn status(agent: &Agent) -> ProviderStatus {
    agent
        .providers()
        .await
        .into_iter()
        .find(|s| s.id == GPT)
        .unwrap()
}

// A fresh signing key per test process. No key, authorization code or token
// lives in a fixture, and only the public part is sent to the verifier.
static ISSUING_KEY: LazyLock<(EncodingKey, Value)> = LazyLock::new(|| {
    let kernel = MemoryKernel::new(NOW).unwrap();
    let mut rng = ChaCha20Rng::from_seed(random(&kernel).unwrap());
    let key = RsaPrivateKey::new(&mut rng, 2048).unwrap();
    let jwks = json!({"keys":[{
        "kid":"local", "kty":"RSA", "alg":"RS256", "use":"sig",
        "n": URL_SAFE_NO_PAD.encode(key.n().to_bytes_be()),
        "e": URL_SAFE_NO_PAD.encode(key.e().to_bytes_be()),
    }]});
    (
        EncodingKey::from_rsa_der(key.to_pkcs1_der().unwrap().as_bytes()),
        jwks,
    )
});

fn sign(claims: &Value) -> String {
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some("local".into());
    jsonwebtoken::encode(&header, claims, &ISSUING_KEY.0).unwrap()
}

#[derive(Default)]
enum Reply {
    #[default]
    View,
    Echo,
    Interrupted,
    Failed(&'static str),
    Event(&'static str),
    Stall,
}

// How the published signing keys answer.
#[derive(Clone, Copy, Default)]
enum Keys {
    #[default]
    Listed,
    Down,
    Stall,
}

#[derive(Default)]
struct Script {
    challenge: String,
    code: String,
    client_id: String,
    identity: String,
    access: String,
    refresh: String,
    scope: &'static str,
    exchanges: usize,
    expired_code: bool,
    no_lifetime: bool,
    keys: Keys,
    catalog_down: bool,
    catalogs: usize,
    rotations: usize,
    refresh_error: Option<StatusCode>,
    refresh_kept: bool,
    refresh_scope: Option<&'static str>,
    refresh_identity: Option<String>,
    revocations: usize,
    revoke_failures: usize,
    turns: usize,
    reply: Reply,
    stalled: Arc<Notify>,
}

type Shared = Arc<Mutex<Script>>;

async fn issue(State(state): State<Shared>, Form(form): Form<HashMap<String, String>>) -> Response {
    let mut s = state.lock().unwrap();
    assert!(form["client_id"] == s.client_id);
    assert!(!form.contains_key("client_secret"));
    assert_eq!(form["resource"], RESOURCE);
    match form["grant_type"].as_str() {
        "authorization_code" => {
            s.exchanges += 1;
            assert_eq!(form["redirect_uri"], "http://127.0.0.1:7802/auth/callback");
            assert!(form["code"] == s.code);
            assert!(
                URL_SAFE_NO_PAD.encode(Sha256::digest(form["code_verifier"].as_bytes()))
                    == s.challenge
            );
            if std::mem::take(&mut s.expired_code) {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"error":"invalid_grant"})),
                )
                    .into_response();
            }
            let mut grant = json!({
                "id_token":s.identity, "access_token":s.access, "refresh_token":s.refresh,
                "token_type":"Bearer", "scope":s.scope,
            });
            if !s.no_lifetime {
                grant["expires_in"] = json!(3600);
            }
            Json(grant).into_response()
        }
        "refresh_token" => {
            assert!(form["refresh_token"] == s.refresh);
            assert!(!form.contains_key("scope"));
            if let Some(status) = s.refresh_error {
                return (
                    status,
                    Json(json!({"error":"invalid_grant","error_description":s.refresh})),
                )
                    .into_response();
            }
            s.rotations += 1;
            s.access = generated_input();
            let mut grant = json!({
                "access_token":s.access, "token_type":"Bearer", "expires_in":3600,
            });
            if !s.refresh_kept {
                s.refresh = generated_input();
                grant["refresh_token"] = json!(s.refresh);
            }
            if let Some(scope) = s.refresh_scope {
                grant["scope"] = json!(scope);
            }
            if let Some(identity) = &s.refresh_identity {
                grant["id_token"] = json!(identity);
            }
            Json(grant).into_response()
        }
        _ => panic!("Unknown grant"),
    }
}

async fn revoke(
    State(state): State<Shared>,
    Form(form): Form<HashMap<String, String>>,
) -> StatusCode {
    let mut s = state.lock().unwrap();
    let (token, hint) = if s.refresh.is_empty() {
        (&s.access, "access_token")
    } else {
        (&s.refresh, "refresh_token")
    };
    assert!(s.client_id == form["client_id"] && *token == form["token"]);
    assert_eq!(form["token_type_hint"], hint);
    s.revocations += 1;
    if s.revocations <= s.revoke_failures {
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        StatusCode::OK
    }
}

async fn keys(State(state): State<Shared>) -> Response {
    let (keys, stalled) = {
        let s = state.lock().unwrap();
        (s.keys, s.stalled.clone())
    };
    match keys {
        Keys::Listed => Json(ISSUING_KEY.1.clone()).into_response(),
        Keys::Down => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Keys::Stall => {
            stalled.notify_one();
            std::future::pending().await
        }
    }
}

async fn catalog(State(state): State<Shared>, headers: HeaderMap) -> Response {
    let mut s = state.lock().unwrap();
    assert!(headers[header::AUTHORIZATION] == format!("Bearer {}", s.access));
    s.catalogs += 1;
    if s.catalog_down {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Json(json!({"models":[
        {"visibility":"hide","slug":"gpt-hidden"},
        {"visibility":"list","slug":"gpt-studio"}
    ]}))
    .into_response()
}

async fn respond(
    State(state): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let mut s = state.lock().unwrap();
    s.turns += 1;
    assert!(headers[header::AUTHORIZATION] == format!("Bearer {}", s.access));
    assert_eq!(body["model"], "gpt-studio");
    assert!(body["stream"] == true && body["store"] == false);
    assert!(body.get("max_output_tokens").is_none());
    assert_eq!(body["input"][0]["role"], "user");
    assert!(
        body["input"][0]["content"]
            .as_str()
            .unwrap()
            .contains("mail-one")
    );
    assert!(body["instructions"].as_str().unwrap().contains("\"says\""));
    let request = body.to_string();
    for secret in [&s.code, &s.access, &s.refresh, &s.identity] {
        assert!(!request.contains(secret));
    }
    let text = if matches!(s.reply, Reply::Echo) {
        &s.access
    } else {
        "The hinges"
    };
    let output = json!({"says":text,"about":["mail-one"]}).to_string() + "\n";
    let mut events = String::from(": ping\r\n\r\n");
    for delta in [&output[..10], &output[10..]] {
        let data = json!({"type":"response.output_text.delta", "delta":delta});
        events.push_str(&format!(
            "event: response.output_text.delta\r\ndata: {data}\r\n\r\n"
        ));
    }
    match s.reply {
        Reply::Stall => {
            s.stalled.notify_one();
            let pending =
                futures_util::stream::pending::<Result<Vec<u8>, std::convert::Infallible>>();
            return Body::from_stream(pending).into_response();
        }
        Reply::Interrupted => {}
        Reply::Event(name) => {
            let data = json!({"type":name});
            events.push_str(&format!("data: {data}\n\n"));
        }
        Reply::Failed(code) => {
            let data = json!({"type":"response.failed", "response":{"error":{"code":code,"message":s.access}}});
            events.push_str(&format!("data: {data}\n\n"));
        }
        _ => events.push_str("data: {\"type\":\"response.completed\"}\n\n"),
    }
    let chunks = events
        .as_bytes()
        .chunks(13)
        .map(|b| Ok::<_, std::convert::Infallible>(b.to_vec()))
        .collect::<Vec<_>>();
    (
        [(header::CONTENT_TYPE, "text/event-stream")],
        Body::from_stream(futures_util::stream::iter(chunks)),
    )
        .into_response()
}

struct Server {
    state: Shared,
    base: String,
    task: JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Server {
    async fn new() -> Self {
        LazyLock::force(&ISSUING_KEY);
        let state = Arc::new(Mutex::new(Script {
            client_id: format!("oaiapp_{}", generated_input()),
            scope: SCOPES,
            ..Default::default()
        }));
        let app = Router::new()
            .route("/api/accounts/oauth/token", post(issue))
            .route("/api/accounts/oauth/revoke", post(revoke))
            .route("/.well-known/jwks.json", get(keys))
            .route("/v1/models", get(catalog))
            .route("/v1/responses", post(respond))
            .with_state(state.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/v1", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { state, base, task }
    }

    fn agent(&self, kernel: Arc<MemoryKernel>) -> Agent {
        let mut agent = open(kernel);
        agent.providers.api.endpoint = Some(self.base.clone());
        agent
    }

    async fn prepare(&self, agent: &Agent, patch: Value) -> String {
        let auth = start(agent).await;
        let mut s = self.state.lock().unwrap();
        s.code = generated_input();
        s.access = generated_input();
        s.refresh = generated_input();
        s.challenge.clone_from(&auth["code_challenge"]);
        let now = agent.kernel.now_ms() / 1000;
        let mut claims = json!({
            "sub":"studio", "iss":ISSUER, "aud":s.client_id, "iat":now, "exp":now+3600,
            "nonce":auth["nonce"], "email":"reader@studio.example", "email_verified":true,
        });
        for (field, value) in patch.as_object().unwrap() {
            claims[field] = value.clone();
        }
        s.identity = sign(&claims);
        let mut query = format!("state={}&code={}", auth["state"], s.code);
        if auth["client_id"] == DYNAMIC {
            query.push_str(&format!("&client_id={}", s.client_id));
        } else {
            assert!(auth["client_id"] == s.client_id);
            assert!(!auth.contains_key("agent_name_hint"));
        }
        query
    }

    fn assert_private(&self, agent: &Agent, output: &str) {
        let s = self.state.lock().unwrap();
        let records = agent.fs.records("provider-credentials").unwrap();
        for secret in [&s.code, &s.identity, &s.access, &s.refresh] {
            assert!(!output.contains(secret));
            assert!(
                records
                    .iter()
                    .all(|(_, r)| !r.windows(secret.len()).any(|b| b == secret.as_bytes()))
            );
        }
    }
}

async fn ask(agent: &Agent, server: &Server) -> std::result::Result<(), NoticeReason> {
    let (tx, mut rx) = mpsc::channel(12);
    agent.ask(drill(false), Some(GPT), tx).await;
    let mut said = false;
    let mut result = Ok(());
    while let Some(event) = rx.recv().await {
        server.assert_private(agent, &serde_json::to_string(&event).unwrap());
        match event {
            AgentEvent::View { view, coming } => {
                assert_eq!(view.provenance, Provenance::Local);
                assert_eq!(coming.unwrap().provider, GPT);
                assert_eq!(view.cards[0].items[0], mail().hits[0].item);
            }
            AgentEvent::Said { model, sentence } => {
                assert!(result.is_ok() && !said);
                assert_eq!(model, "gpt-studio");
                assert_eq!(sentence.text, "The hinges");
                said = true;
            }
            AgentEvent::Notice { notice } => result = Err(notice.reason),
            AgentEvent::Done { .. } => {
                assert_eq!(
                    said,
                    !matches!(
                        server.state.lock().unwrap().reply,
                        Reply::Echo | Reply::Stall
                    )
                );
                return result;
            }
            _ => {}
        }
    }
    panic!("No response")
}

#[tokio::test]
async fn sign_in_restarts_rotates_once_streams_to_completion_and_revokes_the_latest_token() {
    let server = Server::new().await;
    let logs = Logs::default();
    let capture = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .without_time()
        .with_writer(move || capture.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    tracing::trace!("starting sign-in");
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let agent = server.agent(kernel.clone());
    let query = server.prepare(&agent, json!({})).await;
    agent.finish_sign_in(PORT, &query).await.unwrap();
    assert!(agent.finish_sign_in(PORT, &query).await.is_err());
    assert_eq!(server.state.lock().unwrap().exchanges, 1);
    let public = status(&agent).await;
    assert!(matches!(&public.state, ProviderState::Connected {
            model, account: Some(account), method: ConnectMethod::SignIn,
        } if model == "gpt-studio" && account == "reader@studio.example"));
    server.assert_private(&agent, &serde_json::to_string(&public).unwrap());
    {
        let buffer = logs.0.lock().unwrap();
        let trace = String::from_utf8_lossy(&buffer);
        assert!(trace.contains("starting sign-in"));
        server.assert_private(&agent, &trace);
    }
    drop(agent);
    let agent = server.agent(kernel.clone());
    assert!(status(&agent).await == public);
    agent.fs.put(mail().hits.remove(0).item).unwrap();
    kernel.set_now_ms(NOW + 3_550_000);
    let (first, second) = tokio::join!(ask(&agent, &server), ask(&agent, &server));
    assert_eq!((first, second), (Ok(()), Ok(())));
    assert_eq!(server.state.lock().unwrap().rotations, 1);
    server.assert_private(&agent, &String::from_utf8_lossy(&logs.0.lock().unwrap()));
    drop(agent);

    let agent = server.agent(kernel);
    server.state.lock().unwrap().revoke_failures = 1;
    agent.disconnect(GPT).await.unwrap();
    assert_eq!(server.state.lock().unwrap().revocations, 2);
    assert!(
        agent
            .fs
            .record("provider-credentials", "gpt")
            .unwrap()
            .is_none()
    );
    let second = server.prepare(&agent, json!({})).await;
    assert!(!second.contains("client_id="));
    agent.finish_sign_in(PORT, &second).await.unwrap();
    assert!(status(&agent).await == public);
}

#[tokio::test]
async fn expired_code_reuses_only_the_issued_id_and_billing_paths_never_overlap() {
    let server = Server::new().await;
    let agent = server.agent(Arc::new(MemoryKernel::new(NOW).unwrap()));
    let query = server.prepare(&agent, json!({})).await;
    let key = Connect::ApiKey {
        key: generated_input(),
    };
    let error = agent.connect(GPT, key.clone()).await.unwrap_err();
    assert_eq!(error.to_string(), Problem::DisconnectFirst.to_string());
    server.state.lock().unwrap().expired_code = true;
    assert!(agent.finish_sign_in(PORT, &query).await.is_err());
    let retry = server.prepare(&agent, json!({})).await;
    assert!(!retry.contains("client_id="));
    agent.finish_sign_in(PORT, &retry).await.unwrap();
    let error = agent.connect(GPT, key).await.unwrap_err();
    assert_eq!(error.to_string(), Problem::DisconnectFirst.to_string());
    assert!(matches!(
        status(&agent).await.state,
        ProviderState::Connected {
            method: ConnectMethod::SignIn,
            ..
        }
    ));
}

#[tokio::test]
async fn failed_identity_or_consent_never_enables_plan_usage() {
    let server = Server::new().await;
    let agent = server.agent(Arc::new(MemoryKernel::new(NOW).unwrap()));
    for invalid in [
        json!({"iss": "https://elsewhere.example"}),
        json!({"aud":"another"}),
        json!({"exp": NOW/1000, "iat": NOW/1000-300}),
        json!({"nonce":"other"}),
        json!({"nonce":null}),
        json!({"sub":""}),
        json!({"azp":"other"}),
    ] {
        let query = server.prepare(&agent, invalid).await;
        let error = agent.finish_sign_in(PORT, &query).await.unwrap_err();
        server.assert_private(&agent, &format!("{error} {error:?}"));
    }
    let query = server.prepare(&agent, json!({})).await;
    {
        let mut s = server.state.lock().unwrap();
        let offset = s.identity.rfind('.').unwrap() + 1;
        let other = if s.identity[offset..].starts_with('A') {
            "B"
        } else {
            "A"
        };
        s.identity.replace_range(offset..offset + 1, other);
    }
    assert!(agent.finish_sign_in(PORT, &query).await.is_err());
    let query = server.prepare(&agent, json!({})).await;
    server.state.lock().unwrap().scope =
        "openid offline_access resource.invoke chatgpt.tokens.use.directly";
    assert!(agent.finish_sign_in(PORT, &query).await.is_err());
    assert!(matches!(agent.gpt_access().await, Err(Problem::Permission)));
    assert_eq!(start(&agent).await["prompt"], "consent");
    server.state.lock().unwrap().scope = SCOPES;
    let query = server.prepare(&agent, json!({})).await;
    let exchanges = server.state.lock().unwrap().exchanges;
    assert!(
        agent
            .finish_sign_in(PORT, &format!("{query}&client_id=another"))
            .await
            .is_err()
    );
    assert_eq!(server.state.lock().unwrap().exchanges, exchanges);
    assert_eq!(server.state.lock().unwrap().catalogs, 0);
    assert!(
        agent
            .fs
            .record("provider-credentials", "gpt")
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn sign_out_keeps_only_the_sealed_identifiers_and_a_new_account_requires_a_new_client() {
    let server = Server::new().await;
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let agent = server.agent(kernel.clone());
    let host = start(&agent).await["ext_agent_host_id"].clone();
    let old_client = server.state.lock().unwrap().client_id.clone();
    let query = server.prepare(&agent, json!({})).await;
    agent.finish_sign_in(PORT, &query).await.unwrap();
    agent.disconnect(GPT).await.unwrap();
    drop(agent);

    let agent = server.agent(kernel);
    let records = agent.fs.records("provider-credentials").unwrap();
    assert_eq!(records.len(), 1);
    let registration = Registration::load(&agent.fs, agent.kernel.as_ref())
        .unwrap()
        .unwrap();
    assert!(
        serde_json::to_value(registration).unwrap()
            == json!({
                "host_id":host, "binding":{"client_id":old_client, "subject":"studio"}
            })
    );
    for field in [
        host.as_str(),
        &old_client,
        "studio",
        "reader@studio.example",
    ] {
        assert!(
            !records[0]
                .1
                .windows(field.len())
                .any(|w| w == field.as_bytes())
        );
    }
    let query = server.prepare(&agent, json!({"sub":"another"})).await;
    let error = agent.finish_sign_in(PORT, &query).await.unwrap_err();
    assert_eq!(error.to_string(), Problem::OtherAccount.to_string());
    let fresh = start(&agent).await;
    assert_eq!(fresh["client_id"], DYNAMIC);
    assert_eq!(fresh["ext_agent_host_id"], host);
    let reused = server.prepare(&agent, json!({"sub":"another"})).await;
    assert!(agent.finish_sign_in(PORT, &reused).await.is_err());
    assert_eq!(server.state.lock().unwrap().exchanges, 2);
    let new_client = format!("oaiapp_{}", generated_input());
    server.state.lock().unwrap().client_id = new_client.clone();
    let query = server.prepare(&agent, json!({"sub":"another"})).await;
    agent.finish_sign_in(PORT, &query).await.unwrap();
    agent.disconnect(GPT).await.unwrap();
    assert!(start(&agent).await["client_id"] == new_client);
}

#[tokio::test]
async fn records_from_a_backup_without_their_key_need_only_a_new_sign_in() {
    let server = Server::new().await;
    let old = server.agent(Arc::new(MemoryKernel::new(NOW).unwrap()));
    let old_host = start(&old).await["ext_agent_host_id"].clone();
    let query = server.prepare(&old, json!({})).await;
    old.finish_sign_in(PORT, &query).await.unwrap();
    let records = old.fs.records("provider-credentials").unwrap();
    assert_eq!(records.len(), 2);

    for disconnect_first in [false, true] {
        let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
        let agent = server.agent(kernel.clone());
        for (name, sealed) in &records {
            agent
                .fs
                .set_record("provider-credentials", name, sealed)
                .unwrap();
        }
        assert!(matches!(
            status(&agent).await.state,
            ProviderState::Failed { .. }
        ));
        if disconnect_first {
            // Nobody can revoke a token that cannot be read.
            let error = agent.disconnect(GPT).await.unwrap_err();
            assert_eq!(error.to_string(), Problem::Revocation.to_string());
            start(&agent).await;
            agent.disconnect(GPT).await.unwrap();
        }
        let host = start(&agent).await["ext_agent_host_id"].clone();
        assert_ne!(host, old_host);
        let query = server.prepare(&agent, json!({})).await;
        assert!(query.contains("client_id="));
        agent.finish_sign_in(PORT, &query).await.unwrap();
        drop(agent);

        let agent = server.agent(kernel);
        assert!(matches!(
            status(&agent).await.state,
            ProviderState::Connected { .. }
        ));
        agent.disconnect(GPT).await.unwrap();
        assert_eq!(start(&agent).await["ext_agent_host_id"], host);
    }
}

#[tokio::test]
async fn a_limit_outage_or_truncated_stream_is_reported_after_the_sentences_already_shown() {
    let server = Server::new().await;
    let agent = server.agent(Arc::new(MemoryKernel::new(NOW).unwrap()));
    agent.fs.put(mail().hits.remove(0).item).unwrap();
    let query = server.prepare(&agent, json!({})).await;
    agent.finish_sign_in(PORT, &query).await.unwrap();
    for (reply, reason, attempts) in [
        (
            Reply::Failed("subscription_sharing_usage_limit_exceeded"),
            NoticeReason::UsageLimit,
            1,
        ),
        (
            Reply::Failed("subscription_sharing_usage_unavailable"),
            NoticeReason::ProviderUnreachable,
            1,
        ),
        (
            Reply::Failed("subscription_sharing_user_not_eligible"),
            NoticeReason::ProviderRejected,
            1,
        ),
        (
            Reply::Event("response.refusal.done"),
            NoticeReason::ProviderRejected,
            1,
        ),
        (
            Reply::Event("response.incomplete"),
            NoticeReason::ProviderUnreachable,
            1,
        ),
        (Reply::Interrupted, NoticeReason::ProviderUnreachable, 1),
        (Reply::Echo, NoticeReason::InvalidView, 1),
    ] {
        let before = server.state.lock().unwrap().turns;
        server.state.lock().unwrap().reply = reply;
        assert_eq!(ask(&agent, &server).await, Err(reason));
        assert_eq!(server.state.lock().unwrap().turns - before, attempts);
    }
    server.state.lock().unwrap().revoke_failures = 2;
    let error = agent.disconnect(GPT).await.unwrap_err();
    assert!(error.to_string().contains("not confirmed"));
    server.assert_private(&agent, &format!("{error} {error:?}"));
    assert!(matches!(
        status(&agent).await.state,
        ProviderState::Disconnected
    ));
}

#[tokio::test]
async fn disconnect_stops_an_open_inference_stream() {
    let server = Server::new().await;
    let agent = server.agent(Arc::new(MemoryKernel::new(NOW).unwrap()));
    agent.fs.put(mail().hits.remove(0).item).unwrap();
    let query = server.prepare(&agent, json!({})).await;
    agent.finish_sign_in(PORT, &query).await.unwrap();
    let stalled = {
        let mut s = server.state.lock().unwrap();
        s.reply = Reply::Stall;
        s.stalled.clone()
    };
    timeout(Duration::from_secs(3), async {
        let (answer, ()) = tokio::join!(ask(&agent, &server), async {
            stalled.notified().await;
            agent.disconnect(GPT).await.unwrap();
        });
        assert_eq!(answer, Err(NoticeReason::ProviderRejected));
    })
    .await
    .unwrap();
    assert_eq!(server.state.lock().unwrap().turns, 1);
}

#[tokio::test]
async fn a_refresh_outage_keeps_the_grant_but_invalid_grant_clears_it() {
    let server = Server::new().await;
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let agent = server.agent(kernel.clone());
    let query = server.prepare(&agent, json!({})).await;
    agent.finish_sign_in(PORT, &query).await.unwrap();
    kernel.set_now_ms(NOW + 3_600_000);
    server.state.lock().unwrap().refresh_error = Some(StatusCode::SERVICE_UNAVAILABLE);
    assert!(matches!(agent.gpt_access().await, Err(Problem::Outage)));
    assert!(
        agent
            .fs
            .record("provider-credentials", "gpt")
            .unwrap()
            .is_some()
    );
    server.state.lock().unwrap().refresh_error = Some(StatusCode::BAD_REQUEST);
    assert!(matches!(agent.gpt_access().await, Err(Problem::Expired)));
    assert!(
        agent
            .fs
            .record("provider-credentials", "gpt")
            .unwrap()
            .is_none()
    );
    let retry = server.prepare(&agent, json!({})).await;
    assert!(!retry.contains("client_id="));
    agent.finish_sign_in(PORT, &retry).await.unwrap();
    kernel.set_now_ms(NOW + 7_200_000);
    {
        let mut script = server.state.lock().unwrap();
        script.refresh_error = None;
        script.refresh_scope = Some("openid offline_access resource.invoke");
    }
    assert!(matches!(agent.gpt_access().await, Err(Problem::Permission)));
    assert_eq!(server.state.lock().unwrap().revocations, 1);
    assert_eq!(start(&agent).await["prompt"], "consent");
}

#[tokio::test]
async fn a_refresh_that_cannot_be_checked_yet_is_kept_until_it_can() {
    let later = NOW + 3_600_000;
    for (subject, kept) in [("studio", true), ("another", false)] {
        let server = Server::new().await;
        let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
        let agent = server.agent(kernel.clone());
        let query = server.prepare(&agent, json!({})).await;
        agent.finish_sign_in(PORT, &query).await.unwrap();
        kernel.set_now_ms(later);
        {
            let mut s = server.state.lock().unwrap();
            s.keys = Keys::Down;
            s.refresh_identity = Some(sign(&json!({
                "sub":subject, "iss":ISSUER, "aud":s.client_id,
                "iat":later/1000, "exp":later/1000+3600,
            })));
        }
        assert!(matches!(agent.gpt_access().await, Err(Problem::Outage)));
        {
            let mut s = server.state.lock().unwrap();
            s.keys = Keys::Listed;
            s.refresh_identity = None;
        }
        // The stand-in accepts only the latest refresh token.
        assert_eq!(agent.gpt_access().await.is_ok(), kept);
        let s = server.state.lock().unwrap();
        assert_eq!((s.rotations, s.revocations), (2, usize::from(!kept)));
        let record = agent.fs.record("provider-credentials", "gpt").unwrap();
        assert_eq!(record.is_some(), kept);
    }
}

#[tokio::test]
async fn a_refresh_without_a_new_refresh_token_keeps_the_old_one() {
    let server = Server::new().await;
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let agent = server.agent(kernel.clone());
    let query = server.prepare(&agent, json!({})).await;
    agent.finish_sign_in(PORT, &query).await.unwrap();
    server.state.lock().unwrap().refresh_kept = true;
    for hours in 1..=2 {
        kernel.set_now_ms(NOW + hours * 3_600_000);
        assert!(agent.gpt_access().await.is_ok());
    }
    agent.disconnect(GPT).await.unwrap();
    let s = server.state.lock().unwrap();
    assert_eq!((s.rotations, s.revocations), (2, 1));
}

#[tokio::test]
async fn tokens_from_a_refused_sign_in_are_revoked() {
    type Change = fn(&mut Script);
    let cases: [(Value, Change); 6] = [
        (json!({"sub":"another"}), |_| {}),
        (json!({"nonce":"other"}), |_| {}),
        (json!({}), |s| {
            s.scope = "openid offline_access resource.invoke"
        }),
        (json!({}), |s| s.refresh.clear()),
        (json!({}), |s| s.no_lifetime = true),
        (json!({}), |s| s.catalog_down = true),
    ];
    for (claims, change) in cases {
        let server = Server::new().await;
        let agent = server.agent(Arc::new(MemoryKernel::new(NOW).unwrap()));
        let query = server.prepare(&agent, json!({})).await;
        agent.finish_sign_in(PORT, &query).await.unwrap();
        agent.disconnect(GPT).await.unwrap();
        let query = server.prepare(&agent, claims).await;
        change(&mut server.state.lock().unwrap());
        assert!(agent.finish_sign_in(PORT, &query).await.is_err());
        let s = server.state.lock().unwrap();
        assert_eq!((s.exchanges, s.revocations), (2, 2));
    }
}

#[tokio::test]
async fn tokens_from_a_sign_in_that_runs_out_of_time_are_revoked() {
    let server = Server::new().await;
    let agent = server.agent(Arc::new(MemoryKernel::new(NOW).unwrap()));
    let query = server.prepare(&agent, json!({})).await;
    let stalled = {
        let mut s = server.state.lock().unwrap();
        s.keys = Keys::Stall;
        s.stalled.clone()
    };
    let (result, ()) = tokio::join!(agent.finish_sign_in(PORT, &query), async {
        stalled.notified().await;
        tokio::time::pause();
        tokio::time::advance(CONNECT_TIMEOUT).await;
        tokio::time::resume();
    });
    assert_eq!(
        result.unwrap_err().to_string(),
        Problem::Timeout.to_string()
    );
    let s = server.state.lock().unwrap();
    assert_eq!((s.exchanges, s.revocations), (1, 1));
}

// Reads what is there, but cannot seal anything new.
struct ReadOnly(Arc<MemoryKernel>);

impl Kernel for ReadOnly {
    fn info(&self) -> KernelInfo {
        self.0.info()
    }

    fn now_ms(&self) -> i64 {
        self.0.now_ms()
    }

    fn uptime_us(&self) -> u64 {
        self.0.uptime_us()
    }

    fn fill_random(&self, _: &mut [u8]) -> akash_kernel::Result<()> {
        Err(KernelError::Entropy("none left".into()))
    }

    fn volume(&self, name: &str) -> akash_kernel::Result<Box<dyn Volume>> {
        self.0.volume(name)
    }

    fn sealing_key(&self) -> akash_kernel::Result<[u8; 32]> {
        self.0.sealing_key()
    }

    fn set_window_ticket(&self, ticket: Option<&str>) -> akash_kernel::Result<()> {
        self.0.set_window_ticket(ticket)
    }

    fn surface_listener(&self) -> akash_kernel::Result<std::net::TcpListener> {
        self.0.surface_listener()
    }
}

#[tokio::test]
async fn tokens_that_cannot_be_saved_are_revoked() {
    let server = Server::new().await;
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let mut agent = server.agent(kernel.clone());
    let query = server.prepare(&agent, json!({})).await;
    agent.kernel = Arc::new(ReadOnly(kernel.clone()));
    let error = agent.finish_sign_in(PORT, &query).await.unwrap_err();
    assert_eq!(error.to_string(), Problem::Storage.to_string());
    assert_eq!(server.state.lock().unwrap().revocations, 1);

    agent.kernel = kernel.clone();
    let query = server.prepare(&agent, json!({})).await;
    agent.finish_sign_in(PORT, &query).await.unwrap();
    kernel.set_now_ms(NOW + 3_600_000);
    agent.kernel = Arc::new(ReadOnly(kernel));
    assert!(matches!(agent.gpt_access().await, Err(Problem::Storage)));
    let s = server.state.lock().unwrap();
    assert_eq!((s.rotations, s.revocations), (1, 2));
}

#[tokio::test]
async fn only_the_current_unexpired_attempt_can_finish_on_its_original_port() {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let agent = open(kernel.clone());
    assert!(agent.connect(GPT, Connect::SignIn).await.is_err());
    let first = start(&agent).await;
    let second = start(&agent).await;
    for field in ["state", "nonce", "code_challenge"] {
        assert!(first[field] != second[field] && second[field].len() >= 43);
    }
    assert_eq!(first["agent_name_hint"], "AkashOS");
    assert_eq!(first["client_id"], DYNAMIC);
    let host = &first["ext_agent_host_id"];
    assert!(host.starts_with("urn:uuid:"));
    assert_eq!(first["ext_agent_host_id"], second["ext_agent_host_id"]);
    let old = format!("state={}&error=access_denied", first["state"]);
    let valid = format!("state={}&error=access_denied", second["state"]);
    let wrong_port = NonZeroU16::new(7777).unwrap();
    assert!(agent.finish_sign_in(PORT, &old).await.is_err());
    assert!(agent.finish_sign_in(wrong_port, &valid).await.is_err());
    assert!(
        agent
            .finish_sign_in(PORT, &format!("{valid}&state={}", generated_input()))
            .await
            .is_err()
    );
    assert!(matches!(
        status(&agent).await.state,
        ProviderState::AwaitingSignIn { .. }
    ));
    assert!(agent.finish_sign_in(PORT, &valid).await.is_err());
    assert!(matches!(
        status(&agent).await.state,
        ProviderState::Failed { .. }
    ));
    let next = start(&agent).await;
    kernel.set_now_ms(NOW + SIGN_IN_MS);
    assert!(
        agent
            .finish_sign_in(PORT, &format!("state={}", next["state"]))
            .await
            .is_err()
    );
    assert!(matches!(
        status(&agent).await.state,
        ProviderState::Failed { .. }
    ));
    drop(agent);
    let agent = open(kernel);
    assert!(matches!(
        status(&agent).await.state,
        ProviderState::Disconnected
    ));
    let next = start(&agent).await;
    assert_eq!(host, &next["ext_agent_host_id"]);
    agent.disconnect(GPT).await.unwrap();
    assert!(
        agent
            .finish_sign_in(PORT, &format!("state={}", next["state"]))
            .await
            .is_err()
    );
    assert!(matches!(
        status(&agent).await.state,
        ProviderState::Disconnected
    ));
}
