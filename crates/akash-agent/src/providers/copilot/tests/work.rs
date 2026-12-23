//! An agent on a Copilot sign-in, against a stand-in for the CLI. They show what AkashOS
//! asks for and how it reacts, not what the real program does with it.

use std::fs;

use akash_checkpoints::Checkpoints;
use akash_kernel::LinuxKernel;
use akash_proto::{
    MayChange, ProjectId, RunAgent, RunAnswer, RunDetail, RunId, RunReply, RunStart, RunState,
    RunStepKind::{Changed, Finished, Looked, Read, Refused, Said, Started},
    RunWith,
};
use akash_run::{Place, REMINDER, Runs, tools};
use tempfile::TempDir;

use super::*;
use crate::Workers;

const LISTING: &str = "session.tools.getCurrentMetadata";
const HOURS: &str = "friday = 7\nsaturday = 7\n";

/// A small project, and the runs in it.
struct Shop {
    folder: TempDir,
    agent: Arc<Agent>,
    runs: Runs,
}

impl Shop {
    fn new() -> Self {
        Self::with_agent(agent())
    }

    fn with_agent(agent: Agent) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let project = folder.path().join("shop");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("hours.toml"), HOURS).unwrap();
        let (data, keys) = (folder.path().join("data"), folder.path().join("keys"));
        let kernel = LinuxKernel::new(data, keys, "127.0.0.1:0").unwrap();
        let kernel: SharedKernel = Arc::new(kernel.with_project(project).unwrap());
        let place = Place {
            id: ProjectId("shop".into()),
            project: kernel.projects()[0].clone(),
        };
        let agent = Arc::new(agent);
        let workers = Arc::new(Workers::new(agent.clone()));
        let checkpoints = Arc::new(Checkpoints::new(kernel.clone()));
        let runs = Runs::open(kernel, vec![place], workers, checkpoints).unwrap();
        Self {
            folder,
            agent,
            runs,
        }
    }

    fn start(&self) -> RunId {
        self.start_with("Open later on Saturdays.", MayChange::Everything)
    }

    fn start_with(&self, task: &str, may_change: MayChange) -> RunId {
        let run = self.runs.start(RunStart {
            about: None,
            may_change,
            project_id: ProjectId("shop".into()),
            task: task.into(),
            with: RunWith::Model {
                provider: ProviderId::Copilot,
            },
        });
        run.unwrap().run_id
    }

    async fn until(&self, run: &RunId, state: RunState) -> RunDetail {
        let done = |detail: &RunDetail| {
            let now = &detail.run;
            let at_work = matches!(now.state, RunState::Working | RunState::NeedsYou);
            assert!(
                at_work || now.state == state,
                "{:?}: {:?}",
                now.state,
                now.because
            );
            now.state == state
        };
        self.until_it(run, done).await
    }

    async fn until_it(&self, run: &RunId, done: impl Fn(&RunDetail) -> bool) -> RunDetail {
        let mut changed = self.runs.changed();
        loop {
            let detail = self.runs.get(run).unwrap();
            if done(&detail) {
                return detail;
            }
            let next = timeout(Duration::from_secs(600), changed.changed()).await;
            next.expect("Nothing happens any more").unwrap();
        }
    }
}

#[cfg(feature = "test-hooks")]
async fn local_shop() -> Shop {
    let kernel = Arc::new(MemoryKernel::new(0).unwrap());
    let fs = Arc::new(AkashFs::open(kernel.clone()).unwrap());
    let mut agent = Agent::new(fs, kernel).unwrap();
    assert_eq!(
        agent.state(ProviderId::Copilot).await.unwrap(),
        akash_proto::ProviderState::Disconnected
    );
    agent.providers.project_test = true;
    Shop::with_agent(agent)
}

#[cfg(feature = "test-hooks")]
#[tokio::test]
async fn the_local_project_answer_needs_its_line_and_no_sign_in() {
    let shop = local_shop().await;
    let provider = ProviderId::Copilot;
    let akash_proto::ProviderState::Connected {
        model,
        account: None,
        ..
    } = shop.agent.state(provider).await.unwrap()
    else {
        panic!("Expected the stand-in without an account");
    };
    let path = "crates/akash-figures/src/timetable.rs";
    let file = shop.folder.path().join("shop").join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let source = "const WORKDAY: (i64, i64) = (9, 17);";
    fs::write(&file, format!("\n\n{source}\n")).unwrap();
    let ask = || {
        shop.start_with(
            "What hours are always on the timetable?",
            MayChange::Nothing,
        )
    };

    let run = ask();
    let done = shop.until(&run, RunState::Ready).await;
    assert_eq!(done.run.by, RunAgent::Model { provider, model });
    assert_eq!(done.read.len(), 1);
    assert_eq!(done.read[0].path, path);
    assert!(done.changed.is_empty());
    let review = shop.runs.review(&run).unwrap().handed.unwrap();
    let place = review.found[0].place.as_ref().unwrap();
    assert_eq!(place.path, path);
    assert_eq!(place.line, 3);
    assert_eq!(place.lines, [source]);

    fs::write(file, source.replace("17", "18")).unwrap();
    let stale = shop.until(&ask(), RunState::Failed).await;
    assert!(stale.run.report.is_none());
}

#[cfg(feature = "test-hooks")]
#[tokio::test]
async fn the_local_project_change_waits_for_an_answer_and_names_its_lines() {
    use akash_proto::{QuestionState, RunStepKind::Asked};

    let shop = local_shop().await;
    let file = shop.folder.path().join("shop").join("README.md");
    let original = "Teh river is quiet.\n";
    fs::write(&file, original).unwrap();
    let only = |path: &str| MayChange::Only {
        paths: vec![path.into()],
    };
    let fix = |may| shop.start_with("fix the typo in the readme", may);
    for (may, answer, quote) in [
        (
            MayChange::Everything,
            RunReply::Words { text: "yes".into() },
            true,
        ),
        (only("README.md"), RunReply::Choice { choice: 1 }, false),
    ] {
        let run = fix(may);
        let asked = shop.until(&run, RunState::NeedsYou).await;
        assert!(asked.run.report.is_none());
        let steps: Vec<_> = asked.steps.iter().map(|step| step.kind).collect();
        assert!(steps.ends_with(&[Read, Changed, Asked]));
        let question = asked.run.question.unwrap();
        let place = question.place.unwrap();
        assert_eq!(place.path, "README.md");
        assert_eq!(place.line, 1);
        assert_eq!(place.lines, ["The river is quiet."]);
        shop.runs
            .answer(RunAnswer {
                run_id: run.clone(),
                question_id: question.question_id,
                answer,
            })
            .unwrap();
        let done = shop.until(&run, RunState::Ready).await;
        assert!(matches!(
            done.run.question.unwrap().state,
            QuestionState::Answered {
                read_ms: Some(_),
                ..
            }
        ));
        let review = shop.runs.review(&run).unwrap();
        let handed = review.handed.unwrap();
        assert!(handed.unsaid.is_empty());
        assert_eq!(handed.sentences.len(), 1);
        let sentence = &handed.sentences[0];
        assert_eq!(sentence.says, done.run.report.unwrap());
        assert!(sentence.says.0.contains("The river is quiet."));
        assert_eq!(sentence.was.is_some(), quote);
        assert_eq!(sentence.blocks, [0]);
        assert_eq!(review.blocks.len(), 1);
        let block = &review.blocks[0];
        assert_eq!(block.path, "README.md");
        assert_eq!((block.removed, block.added), (1, 1));
        assert_eq!(fs::read_to_string(&file).unwrap(), original);
    }

    let denied = shop.until(&fix(only("hours.toml")), RunState::Failed).await;
    assert!(denied.changed.is_empty());
    assert!(denied.run.question.is_none());
    assert!(denied.run.report.is_none());
}

#[cfg(feature = "test-hooks")]
#[tokio::test(start_paused = true)]
async fn the_local_project_talker_can_be_stopped_in_mid_sentence() {
    let shop = local_shop().await;
    let run = shop.start_with("keep talking until stopped", MayChange::Nothing);
    shop.until_it(&run, |detail| {
        assert_eq!(detail.run.state, RunState::Working);
        detail.run.last.kind == Said && detail.run.saying.is_some()
    })
    .await;
    let stopped = shop.runs.stop(&run).unwrap();
    assert_eq!(stopped.state, RunState::Stopped);
    assert!(stopped.saying.is_none());
    assert_eq!((stopped.read, stopped.changed), (0, 0));
    sleep(Duration::from_secs(30)).await;
    assert_eq!(shop.runs.get(&run).unwrap().run, stopped);
}

/// One run, until the program has ended too.
async fn run(script: &[(&'static str, Reply)], state: RunState) -> (RunDetail, State) {
    let stand_in = StandIn::new(script);
    let shop = Shop::new();
    let run = shop.start();
    let detail = shop.until(&run, state).await;
    stand_in.until(|s| s.ended).await;
    let state = stand_in.state();
    assert!(state.kept.is_empty(), "Still on disk: {:?}", state.calls);
    let hours = fs::read_to_string(shop.folder.path().join("shop/hours.toml"));
    assert_eq!(hours.unwrap(), HOURS);
    (detail, state)
}

fn playing(acts: Vec<Act>) -> [(&'static str, Reply); 1] {
    [(ASKING, Play(vec![acts]))]
}

fn finish() -> [Act; 2] {
    let end = json!({"report": "Saturdays start at 9.", "sentences": [], "not_done": []});
    [Act::Use("finish", end.clone()), Act::Use("finish", end)]
}

fn why(detail: &RunDetail) -> &str {
    &detail.run.because
}

#[tokio::test(start_paused = true)]
async fn a_copilot_agent_works_on_its_copy_with_our_tools_only() {
    let later = json!({"path": "hours.toml", "old": "saturday = 7", "new": "saturday = 9"});
    let mut acts = vec![
        Act::Speak(&["I look at ", "the hours."]),
        Act::Use("read_file", json!({"path": "hours.toml", "from_line": 1})),
        Act::Use("read_file", json!({"path": ".env", "from_line": 1})),
        Act::Use("edit_file", later),
    ];
    acts.extend(finish());
    acts.push(Act::Hang);
    let (done, state) = run(&playing(acts), RunState::Ready).await;

    let model = "gpt-6.1-terra".into();
    let provider = ProviderId::Copilot;
    assert_eq!(done.run.by, RunAgent::Model { provider, model });
    let steps: Vec<_> = done.steps.iter().map(|step| step.kind).collect();
    let expected = [
        Started, Looked, Said, Read, Refused, Changed, Looked, Finished,
    ];
    assert_eq!(steps, expected);
    let said = done.steps[2].said.as_ref().unwrap();
    assert_eq!(said.0, "I look at the hours.");

    let given = state.all("session.create").next().unwrap();
    let ours = tools()
        .into_iter()
        .map(|tool| format!("custom:{}", tool.name));
    assert_eq!(
        given["tools"]["availableTools"],
        json!(ours.collect::<Vec<_>>())
    );
    assert_eq!(given["tools"]["largeOutput"]["enabled"], false);
    assert_eq!(given["agents"]["includedBuiltinAgents"], json!([]));
    let results: Vec<_> = state.all(ANSWERING).map(|sent| &sent["result"]).collect();
    assert_eq!(results.len(), 5);
    for (at, result) in results.iter().enumerate() {
        let kind = if at == 1 { "failure" } else { "success" };
        assert_eq!(result["resultType"], kind, "{result}");
        assert_eq!(result["skipLargeOutputProcessing"], true);
    }
    // The model could still have been writing.
    assert!(state.calls.iter().any(|call| call == "session.abort"));
}

#[tokio::test(start_paused = true)]
async fn copilot_never_hears_the_task_unless_it_shows_exactly_our_tools() {
    let ours = || {
        tools()
            .into_iter()
            .map(|tool| json!({"name": tool.name, "description": ""}))
    };
    let with = |more: Value| Say(json!({"tools": ours().chain([more]).collect::<Vec<_>>()}));
    let fewer = Say(json!({"tools": ours().skip(1).collect::<Vec<_>>()}));
    let bash = with(json!({"name": "bash", "description": ""}));
    let server = json!({"name": "read_file", "description": "", "mcpServerName": "files"});
    for (method, reply, reason) in [
        (LISTING, bash, "tools that AkashOS didn't give it: bash."),
        (LISTING, with(server), "didn't give it: read_file."),
        (LISTING, fewer, "didn't show all the tools"),
        (
            LISTING,
            Say(json!({"tools": null})),
            "didn't show all the tools",
        ),
        (LISTING, Refuse, "didn't say which tools it brings"),
        (
            "session.tools.initializeAndValidate",
            Refuse,
            "didn't say which",
        ),
    ] {
        let (failed, state) = run(&[(method, reply)], RunState::Failed).await;
        assert!(why(&failed).contains(reason), "{}", why(&failed));
        assert_eq!(state.all(ASKING).count(), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn a_run_ends_when_copilot_goes_for_anything_else() {
    let start = "tool.execution_start";
    let ruled = json!({
        "kind": "custom-tool", "toolName": "read_file", "managedApprovalRequired": true
    });
    let helper = json!({"agentId": "helper", "messageId": "said", "deltaContent": "Hello"});
    for (act, reason) in [
        (
            Act::Want(json!({"kind": "shell", "fullCommandText": "ls"})),
            "give it: shell.",
        ),
        (
            Act::Want(json!({"kind": "read", "path": "/etc/passwd"})),
            "give it: read.",
        ),
        (
            Act::Want(json!({"kind": "custom-tool", "toolName": "bash"})),
            "give it: bash.",
        ),
        (
            Act::Want(ruled),
            "A rule of your organization wants a person",
        ),
        (
            Act::Tell(start, json!({"toolName": "view"})),
            "give it: view.",
        ),
        (
            Act::Tell(start, json!({"toolName": "<b>\nFine</b>"})),
            "without a proper name.",
        ),
        (
            Act::Tell("subagent.started", json!({})),
            "give it: another agent.",
        ),
        (
            Act::Tell("assistant.message_delta", helper),
            "give it: another agent.",
        ),
    ] {
        let asks = matches!(act, Act::Want(_));
        let late = json!({"path": "late.md", "text": "Too late.\n"});
        let acts = vec![act, Act::Rush("write_file", late), Act::Hang];
        let (failed, state) = run(&playing(acts), RunState::Failed).await;
        assert!(why(&failed).contains(reason), "{}", why(&failed));
        let untouched = "was stopped. It changed nothing. Your project is untouched.";
        assert!(why(&failed).ends_with(untouched), "{}", why(&failed));
        if asks {
            let decision = state.all(DECIDING).next().unwrap();
            assert_eq!(decision["result"]["kind"], "reject");
        }
        let told = &state.all(ANSWERING).next().unwrap()["result"];
        assert_eq!(told["textResultForLlm"], "This run is over.");
        assert!(failed.changed.is_empty(), "{reason}");
        assert!(state.calls.iter().any(|call| call == "session.abort"));
    }
}

#[tokio::test(start_paused = true)]
async fn a_run_says_so_when_its_conversation_stays_on_the_computer() {
    for stop in [false, true] {
        let acts = if stop {
            vec![Act::Hang]
        } else {
            finish().into()
        };
        let [playing] = playing(acts);
        let stand_in = StandIn::new(&[playing, ("session.delete", Refuse)]);
        let shop = Shop::new();
        let run = shop.start();
        if stop {
            stand_in.until(|s| s.all(ASKING).count() == 1).await;
            shop.runs.stop(&run).unwrap();
        }
        stand_in.until(|s| s.ended).await;
        let told = |detail: &RunDetail| detail.run.last.text.contains("could not be deleted");
        let detail = shop.until_it(&run, told).await;
        let expected = if stop {
            RunState::Stopped
        } else {
            RunState::Ready
        };
        assert_eq!(detail.run.state, expected);
    }
}

#[tokio::test(start_paused = true)]
async fn stopping_and_signing_out_end_a_copilot_agent_in_mid_sentence() {
    for sign_out in [false, true] {
        let half = json!({"messageId": "said", "deltaContent": "I would sugg"});
        let acts = vec![Act::Tell("assistant.message_delta", half), Act::Hang];
        let stand_in = StandIn::new(&playing(acts));
        let shop = Shop::new();
        let run = shop.start();
        let speaks = |detail: &RunDetail| detail.run.saying.is_some();
        shop.until_it(&run, speaks).await;
        let ended = if sign_out {
            shop.agent.disconnect(ProviderId::Copilot).await.unwrap();
            let failed = shop.until(&run, RunState::Failed).await;
            assert!(why(&failed).starts_with("You signed out of Copilot"));
            failed
        } else {
            shop.runs.stop(&run).unwrap();
            shop.until(&run, RunState::Stopped).await
        };
        let said = ended.steps.iter().filter_map(|step| step.said.as_ref());
        assert!(said.map(|said| &*said.0).any(|said| said == "I would sugg"));
        stand_in.until(|s| s.ended).await;
        let State { calls, kept, .. } = stand_in.state();
        assert!(kept.is_empty(), "Still on disk: {calls:?}");
        assert!(calls.iter().any(|call| call == "session.abort"));
    }
}

#[tokio::test(start_paused = true)]
async fn copilot_may_take_minutes_to_start_for_an_agent_but_not_forever() {
    let [connect, create] = ["connect", "session.create"];
    let slowly = Late(Duration::from_secs(150));
    let [hears] = playing(finish().into());
    run(
        &[(connect, slowly.clone()), (create, slowly), hears],
        RunState::Ready,
    )
    .await;
    for step in [connect, create] {
        let (failed, _) = run(&[(step, Silence)], RunState::Failed).await;
        assert!(why(&failed).starts_with("Copilot didn't answer for too long."));
    }
}

#[tokio::test(start_paused = true)]
async fn a_question_can_wait_for_hours_but_a_silent_model_cannot() {
    let question = json!({
        "doing": "Changing the hours.", "sentence": "On Saturdays the shop opens at ___.",
        "path": "hours.toml", "line": 2, "waiting": "Nothing else.",
        "choices": [{"answer": "9", "effect": "Later."}, {"answer": "10", "effect": "Much later."}]
    });
    let stand_in = StandIn::new(&playing(vec![Act::Use("ask_person", question), Act::Hang]));
    let shop = Shop::new();
    let run = shop.start();
    let asked = shop.until(&run, RunState::NeedsYou).await;
    sleep(Duration::from_secs(60 * 60)).await;
    assert_eq!(shop.runs.get(&run).unwrap().run.state, RunState::NeedsYou);
    let answer = RunAnswer {
        run_id: run.clone(),
        question_id: asked.run.question.unwrap().question_id,
        answer: RunReply::Choice { choice: 1 },
    };
    shop.runs.answer(answer).unwrap();
    stand_in.until(|s| s.all(ANSWERING).count() == 1).await;
    let told = stand_in.state().all(ANSWERING).next().unwrap()["result"].to_string();
    assert!(told.contains("10"), "{told}");

    let silent = shop.until(&run, RunState::Failed).await;
    assert!(why(&silent).contains("didn't answer for too long"));
}

#[tokio::test(start_paused = true)]
async fn a_model_that_forgets_to_finish_is_reminded_once() {
    let words = || vec![Act::Speak(&["All done!"])];
    let reminded = [(ASKING, Play(vec![words(), finish().into()]))];
    let (done, state) = run(&reminded, RunState::Ready).await;
    assert_eq!(done.steps.last().unwrap().kind, Finished);
    let heard: Vec<_> = state.all(ASKING).map(|sent| &sent["prompt"]).collect();
    assert!(
        heard[0]
            .as_str()
            .unwrap()
            .contains("Open later on Saturdays.")
    );
    assert_eq!(heard[1], REMINDER);

    let never = [(ASKING, Play(vec![words(), words(), finish().into()]))];
    let (done, state) = run(&never, RunState::Ready).await;
    assert!(why(&done).starts_with("It ended without saying that it was finished."));
    assert_eq!(state.all(ASKING).count(), 2);
}
