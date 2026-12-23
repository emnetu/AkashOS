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
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, DuplexStream},
    sync::mpsc,
    task::JoinSet,
    time::sleep,
};

use super::*;
use crate::{
    Agent,
    providers::tests::{drill, mail},
};

const ASKING: &str = "session.sendAndWait";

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
    Silence,
}
use Reply::{Refuse, Say, Silence};

/// Speaks the CLI's protocol inside the test and, like the CLI, keeps every
/// conversation until it is told to delete it. It is gone the moment it is killed.
#[derive(Clone)]
struct StandIn {
    script: HashMap<&'static str, Reply>,
    state: Arc<Mutex<State>>,
}

#[derive(Clone, Default)]
struct State {
    calls: Vec<String>,
    kept: HashSet<String>,
    writing: bool,
    ended: bool,
}

struct Ended(Arc<Mutex<State>>);

impl Drop for Ended {
    fn drop(&mut self) {
        self.0.lock().unwrap().ended = true;
    }
}

impl StandIn {
    fn new(script: &[(&'static str, Reply)]) -> Self {
        let stand_in = Self {
            script: script.iter().cloned().collect(),
            state: Arc::default(),
        };
        let program = stand_in.clone();
        PROGRAM.set(Some(Box::new(move |_| {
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
        let mut stream = BufReader::new(stream);
        loop {
            let mut size = 0;
            loop {
                let mut line = String::new();
                if stream.read_line(&mut line).await.unwrap() == 0 {
                    return;
                }
                match line.trim().split_once(": ") {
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
            // A program killed right after a call has not acted on it yet.
            sleep(Duration::from_millis(20)).await;
            let mut reply = json!({"jsonrpc": "2.0", "id": id});
            match self.handle(method, &message["params"]) {
                Say(result) => reply["result"] = result,
                Refuse => reply["error"] = json!({"code": -32000, "message": "no"}),
                Silence => continue,
            }
            let reply = reply.to_string();
            let frame = format!("Content-Length: {}\r\n\r\n{reply}", reply.len());
            stream.write_all(frame.as_bytes()).await.unwrap();
        }
    }

    fn handle(&self, method: &str, params: &Value) -> Reply {
        let id = params["sessionId"].as_str().unwrap_or_default().to_owned();
        let scripted = self.script.get(method).cloned();
        let mut state = self.state.lock().unwrap();
        state.calls.push(method.into());
        match method {
            "session.create" => drop(state.kept.insert(id.clone())),
            ASKING => state.writing = matches!(scripted, Some(Silence)),
            "session.abort" => state.writing = false,
            _ => {}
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
                    let plan = json!({
                        "title": "Your unread mail", "layout": "focus",
                        "cards": [{"kind": "email", "variant": "letter", "items": ["mail-one"]}]
                    });
                    json!({"aborted": false, "messageId": "question", "response": {
                        "id": "answer", "timestamp": "", "parentId": null,
                        "type": "assistant.message", "data": {"content": plan.to_string()}
                    }})
                }
                "session.delete" => {
                    json!({"success": !state.writing && state.kept.remove(&id)})
                }
                _ => json!({"success": true}),
            })
        })
    }
}

fn agent() -> Agent {
    let kernel = Arc::new(MemoryKernel::new(0).unwrap());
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

/// What the person sees: an answer, or why there is none.
async fn outcome(mut events: mpsc::Receiver<AgentEvent>) -> Result<(), (NoticeReason, String)> {
    let mut seen = vec![];
    while let Some(event) = events.recv().await {
        match event {
            AgentEvent::View { .. } => seen.push(Ok(())),
            AgentEvent::Notice { notice } => seen.push(Err((notice.reason, notice.detail))),
            _ => {}
        }
    }
    assert_eq!(seen.len(), 1);
    seen.remove(0)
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
        }
        stand_in.until(|s| s.ended).await;
        let State { calls, kept, .. } = stand_in.state();
        assert!(kept.is_empty(), "Still on disk after {step}: {calls:?}");
        // A question still waiting for its conversation is never sent.
        assert_eq!(calls.iter().any(|c| c == ASKING), step == ASKING);
    }
}

#[tokio::test(start_paused = true)]
async fn no_copilot_answer_without_a_confirmed_deletion() {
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
    let (seen, state) = ask(&silent.map(|method| (method, Silence))).await;
    assert_eq!(seen, Some(Problem::Timeout.to_string()));
    assert!(state.calls.iter().any(|c| c == "session.delete"));
}
