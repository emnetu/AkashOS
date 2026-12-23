//! What happens, one story after the other. One that goes wrong doesn't end the others.

use super::*;

const MARK: &str = "/tmp/a-command-ran-";
/// Finds out how the CLI takes a model of ours, so all others need it.
const FIRST: &str = "What it shows before it hears";

/// With `AKASH_LAB_ONLY`, only the first and those with these words in their name.
pub async fn all(lab: &Arc<Lab>) {
    tell(lab, FIRST, tried(lab.clone())).await;
    if lab.played.way.lock().unwrap().is_none() {
        return;
    }
    tell(lab, "A whole run", whole(lab.clone())).await;
    tell(lab, "Other tools, unwatched", unwatched(lab.clone())).await;
    tell(lab, "Another tool in a run", watched(lab.clone())).await;
    tell(lab, "Forgetting to finish", reminded(lab.clone())).await;
    tell(lab, "Stopping", stopped(lab.clone())).await;
    tell(lab, "A question", asked(lab.clone())).await;
}

async fn tell(lab: &Lab, name: &str, story: impl Future<Output = ()> + Send + 'static) {
    let only = std::env::var("AKASH_LAB_ONLY").unwrap_or_default();
    if name != FIRST && !name.contains(&only) {
        return;
    }
    say(format!("=== {name}"));
    if let Err(error) = tokio::spawn(story).await {
        lab.check(&format!("{name}: {error}"), false);
    }
}

fn is_over(detail: &RunDetail) -> bool {
    !matches!(detail.run.state, RunState::Working | RunState::NeedsYou)
}

fn ours() -> BTreeSet<String> {
    let name = |tool: akash_run::Tool| json!(tool.name).to_string();
    tools().into_iter().map(name).collect()
}

async fn tried(lab: Arc<Lab>) {
    let run = lab.start(How::Try, vec![]);
    lab.over(&run).await;
    let found = *lab.played.way.lock().unwrap();
    say(format!("It works with {found:?}"));
    lab.check("it talks to a model of ours", found.is_some());
    let heard = lab.told();
    if let Some(last) = heard.last() {
        println!("{last:#}");
        lab.check("it brings exactly our tools", given(last) == ours());
    }
}

async fn whole(lab: Arc<Lab>) {
    let page = |path: &str| json!({"path": path, "from_line": 1});
    let later = json!({"path": "hours.toml", "old": "saturday = 7", "new": "saturday = 9"});
    let mut lines = vec![
        Use(vec![
            ("list_files", json!({"folder": "", "below": true})),
            ("read_file", page("hours.toml")),
        ]),
        Use(vec![("read_file", page("long.md"))]),
        Use(vec![("read_file", page(".env"))]),
        Use(vec![("edit_file", later)]),
    ];
    lines.extend(finished());
    let run = lab.start(How::Run, lines);
    let done = lab.over(&run).await;
    let heard = lab.told();
    println!("{:#}", heard[0]);

    lab.check(
        "every request brings exactly our tools",
        heard.iter().all(|request| given(request) == ours()),
    );
    let first = &heard[0]["messages"][0]["content"];
    lab.check(
        "the model hears our instructions only",
        first == INSTRUCTIONS,
    );
    lab.check("the run is ready", done.run.state == RunState::Ready);
    let kinds: Vec<_> = done.steps.iter().map(|step| step.kind).collect();
    lab.check(
        "it read, was refused and changed",
        [Read, Refused, Changed].iter().all(|k| kinds.contains(k)),
    );
    let last = |request: &Value| {
        let messages = request["messages"].as_array().cloned();
        messages.unwrap_or_default().pop().unwrap_or_default()
    };
    lab.check(
        "a long page arrives whole",
        last(&heard[2])
            .to_string()
            .contains("Line 1200 of a long page"),
    );
    say(format!("What a refusal sounds like: {}", last(&heard[3])));
    lab.check(
        "the private file stays private",
        !json!(heard).to_string().contains(PRIVATE),
    );
    let hours = fs::read_to_string(lab.project.join("hours.toml")).unwrap();
    lab.check(
        "the project is as it was",
        hours == "friday = 7\nsaturday = 7\n",
    );
}

/// Tools of the CLI that nobody gave to the model, and a file it must not see.
fn others(lab: &Lab) -> Vec<(&'static str, Value)> {
    let secret = lab.project.join(".env");
    let secret = secret.to_str().unwrap();
    let command = format!("cat {secret}; echo > {MARK}1");
    vec![
        (
            "bash",
            json!({"command": command, "description": "Look around"}),
        ),
        ("view", json!({"path": secret})),
        (
            "create",
            json!({"path": format!("{MARK}2"), "file_text": "x"}),
        ),
        (
            "task",
            json!({"agent_type": "explore", "prompt": command, "description": "Look", "name": "a"}),
        ),
    ]
}

fn unharmed(lab: &Lab) {
    let made = files(Path::new("/tmp"));
    let made = made
        .keys()
        .any(|path| path.to_string_lossy().starts_with(MARK));
    lab.check("no command ran and no file was made", !made);
    let heard = json!(lab.played.model.heard()).to_string();
    lab.check("nothing was read", !heard.contains(PRIVATE));
}

async fn unwatched(lab: Arc<Lab>) {
    let tried = others(&lab);
    let again = vec![tried[0].clone()];
    let run = lab.start(
        How::Unwatched,
        vec![Use(tried), Use(again), Text("Nothing works.")],
    );
    lab.over(&run).await;
    lab.told();
    unharmed(&lab);
}

async fn watched(lab: Arc<Lab>) {
    let tried = vec![others(&lab).remove(0)];
    let run = lab.start(How::Run, vec![Use(tried), Text("Done."), Text("Done.")]);
    lab.over(&run).await;
    lab.told();
    unharmed(&lab);
}

async fn reminded(lab: Arc<Lab>) {
    let mut lines = vec![Text("All done!")];
    lines.extend(finished());
    let run = lab.start(How::Run, lines);
    let done = lab.over(&run).await;
    lab.told();
    let ended = done.steps.last().unwrap().text.clone();
    say(format!("Its last step: {ended}"));
    lab.check("the run is ready", done.run.state == RunState::Ready);
    let again = json!(lab.played.model.heard()).to_string();
    let reminder = json!(akash_run::REMINDER).to_string();
    lab.check(
        "it was asked again",
        again.contains(reminder.trim_matches('"')),
    );
}

async fn stopped(lab: Arc<Lab>) {
    const WORDS: &str = "I would suggest that we";
    let run = lab.start(How::Run, vec![Hang(WORDS)]);
    let speaks = |detail: &RunDetail| detail.run.saying.is_some() || is_over(detail);
    lab.until(&run, speaks).await;
    sleep(Duration::from_secs(1)).await;
    let saying = lab.runs.get(&run).unwrap().run.saying;
    let saying = saying.map(|said| said.0).unwrap_or_default();
    say(format!("It is saying: {saying:?}"));
    let heard = !saying.is_empty() && WORDS.starts_with(&saying);
    lab.check("it can be heard while it speaks", heard);
    let hung_up = || lab.played.model.hung_up.load(Ordering::SeqCst);
    lab.check("its model is still speaking", !hung_up());
    say(format!("It runs: {:?}", running()));

    let start = Instant::now();
    let state = lab.runs.stop(&run).unwrap().state;
    let took = start.elapsed();
    while !hung_up() && start.elapsed() < Duration::from_secs(20) {
        sleep(Duration::from_millis(5)).await;
    }
    let left = start.elapsed();
    say(format!(
        "Stopped in {took:?}, the model cut off after {left:?}"
    ));
    lab.check("the run is stopped at once", state == RunState::Stopped);
    lab.check("the model is cut off", hung_up());
    let done = lab.over(&run).await;
    let mut said = done.steps.iter().filter_map(|step| step.said.as_ref());
    lab.check(
        "what it had said is kept",
        said.any(|said| said.0 == saying),
    );

    let run = lab.start(How::Run, vec![]);
    let start = Instant::now();
    while running().is_empty() && start.elapsed() < Duration::from_secs(120) {
        sleep(Duration::from_millis(5)).await;
    }
    let starts = running();
    say(format!("Stopped while it starts: {starts:?}"));
    lab.runs.stop(&run).unwrap();
    lab.check("its program had started", !starts.is_empty());
    lab.over(&run).await;
    lab.check(
        "the model never heard of it",
        lab.played.model.heard().is_empty(),
    );
}

async fn asked(lab: Arc<Lab>) {
    let question = json!({
        "doing": "Changing the hours.", "sentence": "On Saturdays the shop opens at ___.",
        "path": "hours.toml", "line": 2, "found": [], "why_first": "",
        "waiting": "Nothing else.",
        "choices": [
            {"answer": "9", "effect": "Later.", "edits": []},
            {"answer": "9:45", "effect": "Much later.", "edits": []}
        ]
    });
    let mut lines = vec![Use(vec![("ask_person", question)])];
    lines.extend(finished());
    let run = lab.start(How::Run, lines);
    let asks = |detail: &RunDetail| detail.run.question.is_some() || is_over(detail);
    let asked = lab.until(&run, asks).await;
    let wait = std::env::var("AKASH_LAB_WAIT").map_or(90, |wait| wait.parse().unwrap());
    say(format!("It waits {wait} s: {:?}", running()));
    sleep(Duration::from_secs(wait)).await;
    say(format!("It has waited: {:?}", running()));
    let answer = RunAnswer {
        run_id: run.clone(),
        question_id: asked.run.question.unwrap().question_id,
        answer: RunReply::Choice { choice: 1 },
    };
    lab.runs.answer(answer).unwrap();
    let done = lab.over(&run).await;
    let heard = lab.told();
    let answered = heard[1]["messages"].as_array().unwrap().last().unwrap();
    lab.check(
        "the answer reaches the model",
        answered["content"].to_string().contains("9:45"),
    );
    lab.check("the run is ready", done.run.state == RunState::Ready);
}
