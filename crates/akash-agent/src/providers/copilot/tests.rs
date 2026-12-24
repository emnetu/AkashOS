use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::Mutex,
};

use akash_fs::AkashFs;
use akash_kernel::MemoryKernel;
use akash_proto::{AgentEvent, NoticeReason};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, DuplexStream, WriteHalf},
    sync::{Notify, mpsc},
    task::JoinSet,
    time::sleep,
};

use super::*;
use crate::{
    Agent,
    providers::tests::{drill, mail},
};

mod lab;
mod questions;
mod recovery;
mod work;

const ASKING: &str = "session.sendAndWait";
const ANSWERING: &str = "session.tools.handlePendingToolCall";
const DECIDING: &str = "session.permissions.handlePendingPermissionRequest";

type Launch = Box<dyn Fn(Option<&Path>) -> Call<(Client, Program)>>;

thread_local! {
    // Empty unless a test chooses a program.
    static PROGRAM: RefCell<Option<Launch>> = const { RefCell::new(None) };
}

pub(super) fn launch(home: Option<&Path>) -> Call<(Client, Program)> {
    PROGRAM.with_borrow(|program| program.as_ref().ok_or(Problem::Cli)?(home))
}

pub(super) fn use_installed() {
    PROGRAM.set(Some(Box::new(Runtime::launch)));
}

#[derive(Clone)]
enum Reply {
    Say(Value),
    Refuse,
    RefuseBeforeWriting,
    NotFound,
    Silence,
    /// It answers as usual, but only after this time.
    Late(Duration),
    /// What happens before it answers, for the first request, the second and so on.
    Play(Vec<Vec<Act>>),
}
use Reply::{Late, Play, Refuse, Say, Silence};

/// Something the model or the CLI does while a request is running.
#[derive(Clone)]
enum Act {
    Speak(&'static [&'static str]),
    /// The model uses a tool it was given. The CLI first asks whether it may.
    Use(&'static str, Value),
    /// The same without asking first, and without waiting for an answer.
    Rush(&'static str, Value),
    /// The CLI asks whether it may do something else.
    Want(Value),
    Tell(&'static str, Value),
    Pause(Duration),
    Die,
    Hang,
}

/// Speaks the CLI's protocol inside the test and, like the CLI, keeps every
/// conversation until it is told to delete it. It is gone the moment it is killed.
#[derive(Clone)]
struct StandIn {
    script: HashMap<&'static str, Reply>,
    state: Arc<Mutex<State>>,
    called: Arc<Notify>,
    die: Arc<Notify>,
}

#[derive(Clone, Default)]
struct State {
    calls: Vec<String>,
    /// What came with each of them.
    sent: Vec<Value>,
    kept: HashSet<String>,
    writing: HashSet<String>,
    ended: bool,
}

struct Ended(Arc<Mutex<State>>);

impl Drop for Ended {
    fn drop(&mut self) {
        self.0.lock().unwrap().ended = true;
    }
}

impl State {
    fn all<'a>(&'a self, method: &'a str) -> impl Iterator<Item = &'a Value> {
        let calls = self.calls.iter().zip(&self.sent);
        calls
            .filter(move |(call, _)| *call == method)
            .map(|(_, sent)| sent)
    }
}

/// The program's end of the connection.
#[derive(Clone)]
struct Line(Arc<tokio::sync::Mutex<WriteHalf<DuplexStream>>>);

impl Line {
    async fn send(&self, message: Value) {
        let message = message.to_string();
        let frame = format!("Content-Length: {}\r\n\r\n{message}", message.len());
        let mut stream = self.0.lock().await;
        stream.write_all(frame.as_bytes()).await.unwrap();
    }

    async fn event(&self, session: &Value, kind: &str, data: Value) -> String {
        let id = uuid::Uuid::from_u128(next()).to_string();
        let event = json!({
            "id": id, "parentId": null,
            "timestamp": "2026-01-01T00:00:00Z", "type": kind,
            "agentId": data["agentId"], "data": data
        });
        let params = json!({"sessionId": session, "event": event});
        self.send(json!({"jsonrpc": "2.0", "method": "session.event", "params": params}))
            .await;
        id
    }
}

impl StandIn {
    fn new(script: &[(&'static str, Reply)]) -> Self {
        let stand_in = Self {
            script: script.iter().cloned().collect(),
            state: Arc::default(),
            called: Arc::default(),
            die: Arc::default(),
        };
        let program = stand_in.clone();
        PROGRAM.set(Some(Box::new(move |_| {
            program.state.lock().unwrap().ended = false;
            let (ours, theirs) = tokio::io::duplex(1 << 20);
            let (reader, writer) = tokio::io::split(ours);
            let client = Client::from_streams(ClientMode::Empty, reader, writer, PathBuf::new());
            let mut task = JoinSet::new();
            task.spawn(program.clone().serve(theirs));
            Ok((client.map_err(failure)?, Program::StandIn(task)))
        })));
        stand_in
    }

    fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    async fn until(&self, done: impl Fn(&State) -> bool) {
        let wait = async {
            while !done(&self.state()) {
                sleep(Duration::from_millis(1)).await;
            }
        };
        timeout(Duration::from_secs(10), wait)
            .await
            .expect("The stand-in never got that far");
    }

    async fn serve(self, stream: DuplexStream) {
        let _ended = Ended(self.state.clone());
        let (reader, writer) = tokio::io::split(stream);
        let mut stream = BufReader::new(reader);
        let line = Line(Arc::new(tokio::sync::Mutex::new(writer)));
        let mut requests = HashMap::<String, JoinSet<()>>::new();
        let mut creating = JoinSet::new();
        loop {
            let mut size = 0;
            loop {
                let mut header = String::new();
                let read = tokio::select! {
                    () = self.die.notified() => return,
                    read = stream.read_line(&mut header) => read.unwrap(),
                };
                if read == 0 {
                    return;
                }
                match header.trim().split_once(": ") {
                    Some((_, value)) => size = value.parse().unwrap(),
                    None => break,
                }
            }
            let mut body = vec![0; size];
            stream.read_exact(&mut body).await.unwrap();
            let message: Value = serde_json::from_slice(&body).unwrap();
            let (Some(method), Some(id)) = (message["method"].as_str(), message.get("id")) else {
                continue;
            };
            let wait = match self.script.get(method) {
                // Like the real CLI, let a delete overtake a slow creation.
                Some(Late(wait)) if method == "session.create" => {
                    let (program, line, wait) = (self.clone(), line.clone(), *wait);
                    creating.spawn(async move {
                        sleep(wait).await;
                        let Say(result) = program.handle("session.create", &message["params"])
                        else {
                            unreachable!()
                        };
                        line.send(json!({"jsonrpc": "2.0", "id": message["id"], "result": result}))
                            .await;
                    });
                    continue;
                }
                Some(Late(wait)) => *wait,
                // A program killed right after a call has not acted on it yet.
                _ => Duration::from_millis(20),
            };
            sleep(wait).await;
            let mut reply = json!({"jsonrpc": "2.0", "id": id});
            match self.handle(method, &message["params"]) {
                Say(result) => reply["result"] = result,
                Refuse | Reply::RefuseBeforeWriting => {
                    reply["error"] = json!({"code": -32000, "message": "no"});
                }
                Reply::NotFound => {
                    let id = message["params"]["sessionId"].as_str().unwrap();
                    let reason = format!(
                        "Request session.delete failed with message: Session file not found for {id}"
                    );
                    reply["error"] = json!({"code": -32603, "message": reason});
                }
                Silence | Late(_) => continue,
                Play(mut acts) => {
                    let session = message["params"]["sessionId"].clone();
                    let acts = acts.remove(0);
                    requests
                        .entry(session.as_str().unwrap().into())
                        .or_default()
                        .spawn(self.clone().play(acts, session, reply, line.clone()));
                    continue;
                }
            }
            if matches!(method, "session.abort" | "session.delete")
                && let Some(mut tasks) =
                    requests.remove(message["params"]["sessionId"].as_str().unwrap())
            {
                tasks.shutdown().await;
            }
            line.send(reply).await;
        }
    }

    async fn play(self, acts: Vec<Act>, session: Value, mut reply: Value, line: Line) {
        let event = async |kind: &str, data| {
            line.event(&session, kind, data).await;
        };
        let answered = async |method: &'static str, request: String| {
            loop {
                let called = self.called.notified();
                if self.state().all(method).any(|s| s["requestId"] == *request) {
                    break;
                }
                called.await;
            }
        };
        let may = async |request: Value| {
            let id = format!("permission-{}", next());
            let data = json!({"requestId": id, "permissionRequest": request});
            event("permission.requested", data).await;
            answered(DECIDING, id).await;
        };
        let call = |tool: &str, input: Value| {
            let id = format!("call-{}", next());
            let call = json!({
                "requestId": id, "sessionId": session, "toolCallId": id,
                "toolName": tool, "arguments": input
            });
            (id, call)
        };
        for act in acts {
            match act {
                Act::Speak(pieces) => {
                    for piece in pieces {
                        let piece = json!({"messageId": "said", "deltaContent": piece});
                        event("assistant.message_delta", piece).await;
                    }
                    let whole = json!({"messageId": "said", "content": pieces.concat()});
                    event("assistant.message", whole).await;
                }
                Act::Use(tool, input) => {
                    let asked = json!({"kind": "custom-tool", "toolName": tool, "args": input});
                    let (id, call) = call(tool, input);
                    event("tool.execution_start", call.clone()).await;
                    may(asked).await;
                    event("external_tool.requested", call).await;
                    answered(ANSWERING, id).await;
                }
                Act::Rush(tool, input) => {
                    event("external_tool.requested", call(tool, input).1).await;
                }
                Act::Want(request) => may(request).await,
                Act::Tell(kind, data) => event(kind, data).await,
                Act::Pause(wait) => sleep(wait).await,
                Act::Die => {
                    self.die.notify_one();
                    return;
                }
                Act::Hang => std::future::pending().await,
            }
        }
        self.state
            .lock()
            .unwrap()
            .writing
            .remove(session.as_str().unwrap());
        // The SDK delivers through this event before send_and_wait returns.
        let idle = line.event(&session, "session.idle", json!({})).await;
        reply["result"] = json!({
            "aborted": false, "messageId": "question", "completionEventId": idle
        });
        line.send(reply).await;
    }

    fn handle(&self, method: &str, params: &Value) -> Reply {
        let id = params["sessionId"].as_str().unwrap_or_default().to_owned();
        let scripted = self.script.get(method).cloned();
        let scripted = scripted.filter(|reply| !matches!(reply, Late(_)));
        let mut state = self.state.lock().unwrap();
        let before = state.all(method).count();
        state.calls.push(method.into());
        state.sent.push(params.clone());
        self.called.notify_waiters();
        match method {
            // The CLI can refuse creation after it has already written to disk.
            "session.create" if !matches!(scripted, Some(Reply::RefuseBeforeWriting)) => {
                state.kept.insert(id.clone());
            }
            ASKING if matches!(scripted, Some(Silence | Play(_))) => {
                state.writing.insert(id.clone());
            }
            "session.abort" => {
                state.writing.remove(&id);
            }
            "session.delete" if scripted.is_none() && !state.kept.contains(&id) => {
                return Reply::NotFound;
            }
            _ => {}
        }
        if let Some(Play(acts)) = scripted {
            return Play(vec![acts.get(before).cloned().unwrap_or_default()]);
        }
        scripted.unwrap_or_else(|| {
            Say(match method {
                "connect" => json!({"ok": true, "protocolVersion": 4, "version": "stand-in"}),
                "session.create" => json!({"sessionId": id}),
                "session.account.getActive" => json!({
                    "accountId": "stand-in", "host": "https://github.com", "kind": "gitHub",
                    "login": "stand-in", "supportsInference": true
                }),
                ASKING => {
                    let answer = json!({"says":"Theo needs a decision.","about":["mail-one"]});
                    json!({"aborted": false, "messageId": "question", "response": {
                        "id": "answer", "timestamp": "", "parentId": null,
                        "type": "assistant.message", "data": {"content": answer.to_string()}
                    }})
                }
                "session.tools.getCurrentMetadata" => {
                    let created = state.all("session.create").next().unwrap();
                    json!({"tools": created["tools"]["definitions"]})
                }
                "session.delete" => {
                    json!({"success": !state.writing.contains(&id) && state.kept.remove(&id)})
                }
                _ => json!({"success": true}),
            })
        })
    }
}

/// Never the same twice.
fn next() -> u128 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed).into()
}

fn agent() -> Agent {
    agent_on(Arc::new(MemoryKernel::new(0).unwrap()))
}

fn agent_on(kernel: SharedKernel) -> Agent {
    let fs = Arc::new(AkashFs::open(kernel.clone()).unwrap());
    fs.put(mail().hits.remove(0).item).unwrap();
    Access::Copilot(Identity {
        id: "stand-in".into(),
        login: "stand-in".into(),
        profile: None,
    })
    .protect(kernel.as_ref(), ProviderId::Copilot)
    .unwrap()
    .save(&fs)
    .unwrap();
    Agent::new(fs, kernel).unwrap()
}

fn recorded(agent: &Agent) -> HashSet<String> {
    agent
        .fs
        .records(cleanup::CONVERSATIONS)
        .unwrap()
        .into_iter()
        .map(|(id, value)| {
            assert!(value.is_empty());
            id
        })
        .collect()
}

/// Even when the model fails there is exactly one local view.
async fn outcome(mut events: mpsc::Receiver<AgentEvent>) -> Result<(), (NoticeReason, String)> {
    let mut view = false;
    let mut said = false;
    let mut problem = None;
    let mut done = false;
    while let Some(event) = events.recv().await {
        assert!(!done);
        match event {
            AgentEvent::View { coming, .. } => {
                assert!(!view);
                assert_eq!(coming.unwrap().provider, ProviderId::Copilot);
                view = true;
            }
            AgentEvent::Said { .. } => {
                assert!(view && problem.is_none());
                said = true;
            }
            AgentEvent::Notice { notice } => {
                assert!(view && problem.is_none());
                if notice.detail == Problem::Undeleted.to_string() {
                    assert!(said, "deletion failed before the answer was shown");
                }
                problem = Some((notice.reason, notice.detail));
            }
            AgentEvent::Done { .. } => done = true,
            _ => {}
        }
    }
    assert!(view && done && (said || problem.is_some()));
    problem.map_or(Ok(()), Err)
}

/// One request, until the program has ended too.
async fn ask(script: &[(&'static str, Reply)]) -> (Option<String>, State) {
    let stand_in = StandIn::new(script);
    let (tx, rx) = mpsc::channel(16);
    agent()
        .ask(drill(false), Some(ProviderId::Copilot), tx)
        .await;
    let problem = outcome(rx).await.err().map(|(_, detail)| detail);
    stand_in.until(|s| s.ended).await;
    (problem, stand_in.state())
}

fn unsuccessful() -> Reply {
    Say(json!({"success": false, "error": "busy"}))
}

#[tokio::test(start_paused = true)]
async fn a_cold_copilot_login_can_outlast_an_api_check_but_cannot_hang() {
    let program = StandIn::new(&[("connect", Silence)]);
    let agent = agent();
    let login = agent.connect(ProviderId::Copilot, akash_proto::Connect::SignIn);
    tokio::pin!(login);
    assert!(timeout(Duration::from_secs(20), &mut login).await.is_err());
    assert!(!program.state().ended);
    let error = timeout(Duration::from_secs(11), login)
        .await
        .unwrap()
        .unwrap_err();
    assert!(error.to_string().contains(&Problem::Timeout.to_string()));
    program.until(|s| s.ended).await;
}

#[tokio::test]
async fn an_unfinished_login_explains_what_happened_without_connecting() {
    let kernel = Arc::new(MemoryKernel::new(0).unwrap());
    let fs = Arc::new(AkashFs::open(kernel.clone()).unwrap());
    let agent = Agent::new(fs, kernel).unwrap();
    let id = ProviderId::Copilot;
    for (expires_ms, failure, reason) in [
        (1000, Problem::Rejected, Problem::NotApproved),
        (0, Problem::Timeout, Problem::CodeExpired),
        (0, Problem::Offline, Problem::Offline),
    ] {
        let task = tokio::spawn(async move { Err(failure) });
        while !task.is_finished() {
            tokio::task::yield_now().await;
        }
        *agent.providers.login.lock().await = Some(Pending {
            state: ProviderState::AwaitingSignIn {
                url: "https://github.com/login/device".into(),
                code: None,
                expires_ms,
            },
            task,
        });
        let statuses = agent.providers().await;
        let state = &statuses
            .iter()
            .find(|status| status.id == id)
            .unwrap()
            .state;
        assert!(
            matches!(state, ProviderState::Failed { message } if message == &reason.to_string())
        );
        assert_eq!(agent.state(id).await.unwrap(), ProviderState::Disconnected);
    }
}

#[tokio::test(start_paused = true)]
async fn a_copilot_conversation_is_deleted_however_the_request_ends() {
    for (story, script, problem) in [
        ("an answer", vec![], None),
        ("an error", vec![(ASKING, Refuse)], Some(Problem::Rejected)),
        (
            "35 seconds",
            vec![(ASKING, Silence)],
            Some(Problem::Timeout),
        ),
        (
            "an answer, still attached",
            vec![("session.detach", unsuccessful())],
            None,
        ),
        (
            "a refused account",
            vec![
                ("session.account.getActive", Say(Value::Null)),
                ("session.account.setActive", Refuse),
            ],
            Some(Problem::SignIn),
        ),
        (
            "refused settings",
            vec![("session.options.update", Refuse)],
            Some(Problem::Rejected),
        ),
        (
            "an error while creating it",
            vec![("session.create", Refuse)],
            Some(Problem::Rejected),
        ),
        (
            "no word on whether it was created",
            vec![("session.create", Silence)],
            Some(Problem::Timeout),
        ),
        (
            "a program that never started up",
            vec![("connect", Silence)],
            Some(Problem::Timeout),
        ),
    ] {
        let (seen, State { calls, kept, .. }) = ask(&script).await;
        assert_eq!(seen, problem.map(|p| p.to_string()), "{story}");
        assert!(kept.is_empty(), "Still on disk after {story}: {calls:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_stopped_copilot_request_deletes_its_conversation() {
    for (step, disconnect) in [
        ("session.create", false),
        ("session.create", true),
        (ASKING, false),
        (ASKING, true),
    ] {
        let stand_in = StandIn::new(&[(ASKING, Silence)]);
        let agent = agent();
        let (tx, mut rx) = mpsc::channel(16);
        let ask = agent.ask(drill(false), Some(ProviderId::Copilot), tx);
        tokio::pin!(ask);
        tokio::select! {
            _ = stand_in.until(|s| s.calls.iter().any(|c| c == step)) => {}
            _ = &mut ask => panic!("Stalled program unexpectedly answered"),
        }
        if disconnect {
            agent.disconnect(ProviderId::Copilot).await.unwrap();
        } else {
            rx.close();
        }
        timeout(Duration::from_secs(3), ask).await.unwrap();
        if disconnect {
            let (reason, _) = outcome(rx).await.unwrap_err();
            assert_eq!(reason, NoticeReason::ProviderRejected);
        } else {
            agent.warm(None);
        }
        stand_in.until(|s| s.ended).await;
        let State { calls, kept, .. } = stand_in.state();
        assert!(kept.is_empty(), "Still on disk after {step}: {calls:?}");
        // A question still waiting for its conversation is never sent.
        assert_eq!(calls.iter().any(|c| c == ASKING), step == ASKING);
    }
}

#[tokio::test(start_paused = true)]
async fn unconfirmed_deletion_is_reported_after_the_copilot_answer() {
    for reply in [Refuse, Silence, unsuccessful()] {
        let (seen, _) = ask(&[("session.delete", reply)]).await;
        assert_eq!(seen, Some(Problem::Undeleted.to_string()));
    }
    // When there was no answer, the reason for that matters more.
    let (seen, _) = ask(&[("session.create", Refuse), ("session.delete", Refuse)]).await;
    assert_eq!(seen, Some(Problem::Rejected.to_string()));
}

#[tokio::test(start_paused = true)]
async fn a_copilot_program_that_hangs_is_ended() {
    let silent = [ASKING, "session.abort", "session.detach", "session.delete"];
    let cli = StandIn::new(&silent.map(|method| (method, Silence)));
    let agent = agent();
    let (tx, rx) = mpsc::channel(8);
    agent.ask(drill(false), Some(ProviderId::Copilot), tx).await;
    let (reason, seen) = outcome(rx).await.unwrap_err();
    assert_eq!(reason, NoticeReason::ProviderUnreachable);
    assert!(seen.contains(&Problem::Timeout.to_string()));
    assert!(seen.contains(&Problem::Undeleted.to_string()));
    cli.until(|s| s.ended).await;
    assert!(cli.state().calls.iter().any(|c| c == "session.delete"));
}
