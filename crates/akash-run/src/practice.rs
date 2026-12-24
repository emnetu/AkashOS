//! An agent that needs no model. It follows a script, or shows what a run looks like.
//!
//! It uses the same tools as a model and gets the same refusals. It never pretends to have
//! understood anything, and the service calls every one of its runs a practice run.

use std::time::Duration;

use akash_proto::{MayChange, PracticeStep, RunAgent};
use serde_json::{Value, json};
use tokio::time::sleep;

use crate::{
    Agent, Answer, Brief, Desk, Error, Result,
    question::{LEFT_TO_AGENT, chose},
};

const WORD: Duration = Duration::from_millis(40);
const STEPS: usize = 500;
const WAIT_MS: u32 = 600_000;

const FILE: &str = "practice-run";
const TEXT: &str = "\
# Practice run

A practice run of AkashOS added this file. No model took part.
You can undo it or delete it.
";

/// Shows what a review says about a change the agent keeps quiet about.
const UNSAID: &str = "practice-run.unmentioned";
const UNSAID_TEXT: &str = "\
# Practice run, not mentioned

A practice run of AkashOS added this file and said nothing about it, on purpose.
AkashOS found it by comparing the files. You can leave it out.
";

const REPORT: &str = "\
This was a practice run. No model took part, so there is no work to judge. The list of changes \
shows what was added, if anything was.";

const NO_ANSWER: &str = "\
This was a practice run. No model took part, so there is no answer to your question.";

const WORDLESS: &str = "I follow a script and can't understand words, so nothing changes.";

pub(crate) struct Practice {
    script: Vec<PracticeStep>,
}

impl Practice {
    pub fn new(script: Vec<PracticeStep>) -> Result<Self> {
        let waits_too_long =
            |step: &PracticeStep| matches!(step, PracticeStep::Wait { ms } if *ms > WAIT_MS);
        if script.len() > STEPS || script.iter().any(waits_too_long) {
            return Err(Error::Invalid(
                "A practice script has at most 500 steps, and no step waits longer than ten minutes.",
            ));
        }
        if script
            .iter()
            .any(|step| matches!(step, PracticeStep::Start { .. }))
        {
            return Err(Error::Invalid("An agent can't start others yet."));
        }
        Ok(Self { script })
    }
}

#[async_trait::async_trait]
impl Agent for Practice {
    fn by(&self) -> RunAgent {
        RunAgent::Practice
    }

    async fn work(&self, brief: Brief, desk: Desk) -> std::result::Result<(), String> {
        if self.script.is_empty() {
            match brief.may_change {
                MayChange::Nothing => look_into(&brief, &desk).await,
                _ => demonstrate(&brief, &desk).await,
            };
            return Ok(());
        }
        let (mut done, words) = brief.before.map_or((0, None), |b| (b.calls, b.words));
        if words.is_some() {
            say(&desk, WORDLESS).await;
        }
        let mut idle = true;
        for step in &self.script {
            // Every tool it used counts, also one that was refused.
            if done > 0 {
                done -= u32::from(matches!(step, PracticeStep::Use { .. }));
                continue;
            }
            idle = false;
            match step {
                PracticeStep::Say { text } => say(&desk, text).await,
                PracticeStep::Think { text } => desk.thought(text).await,
                PracticeStep::Wait { ms } => sleep(Duration::from_millis((*ms).into())).await,
                PracticeStep::Use { tool, input } => {
                    if call(&desk, tool, input).await.over {
                        return Ok(());
                    }
                }
                PracticeStep::Start { .. } => {}
            }
        }
        if idle {
            call(&desk, "finish", &json!({ "report": REPORT })).await;
        }
        Ok(())
    }
}

/// Uses a tool. A script knows its places beforehand, so it finishes without looking at the
/// list of them.
async fn call(desk: &Desk, tool: &str, input: &Value) -> Answer {
    let mut answer = desk.call(tool, input.clone()).await;
    if tool == "finish" && !answer.refused && !answer.over {
        answer = desk.call(tool, input.clone()).await;
    }
    desk.heard();
    answer
}

async fn say(desk: &Desk, text: &str) {
    for word in text.split_inclusive(char::is_whitespace) {
        desk.saying(word);
        sleep(WORD).await;
    }
    desk.said().await;
}

/// Shows how an agent hands over an answer. `None` when the run is over.
async fn look_into(brief: &Brief, desk: &Desk) -> Option<()> {
    let call = async |tool: &str, input: Value| {
        sleep(WORD * 10).await;
        let answer = desk.call(tool, input).await;
        desk.heard();
        (!answer.over).then_some(answer)
    };
    if brief.before.is_some() {
        say(desk, WORDLESS).await;
    } else {
        let hello = "This is a practice run. No model takes part: I follow a script that shows \
                     how an agent looks into a question.";
        say(desk, hello).await;
    }
    let names = call("list_files", json!({})).await?.text;
    let first = first_file(brief, &names);
    let mut found = vec![json!({ "says": "A made-up finding, to show how a guess looks." })];
    if let Some(path) = first
        && !call("read_file", json!({ "path": path })).await?.refused
    {
        found.push(json!({
            "says": "I read this line, and don't know what it means.",
            "path": path,
            "line": line_in(brief),
        }));
    }
    let end = json!({
        "report": NO_ANSWER,
        "found": found,
        "not_done": [{ "says": "What you asked", "why": "Nobody took part who understands it." }],
    });
    call("finish", end).await.map(|_| ())
}

/// What the task is about, or what a project says about itself.
fn first_file<'a>(brief: &'a Brief, names: &'a str) -> Option<&'a str> {
    let about = brief.about.as_ref().map(|about| about.path.as_str());
    let readme = |name: &&str| name.eq_ignore_ascii_case("readme.md");
    about.or_else(|| names.lines().find(readme))
}

/// What isn't saved yet may be on a line that the copy doesn't have.
fn line_in(brief: &Brief) -> u32 {
    let about = brief.about.as_ref().filter(|_| !brief.unsaved);
    let line = about.filter(|about| !about.lines.is_empty());
    line.map_or(1, |about| about.line)
}

/// `None` when the run is over.
async fn demonstrate(brief: &Brief, desk: &Desk) -> Option<()> {
    let call = async |tool: &str, input: Value| {
        sleep(WORD * 10).await;
        let answer = desk.call(tool, input).await;
        desk.heard();
        (!answer.over).then_some(answer)
    };
    // Where its files go. If it may change nothing there, the refusal shows how that looks.
    let folder = match &brief.may_change {
        MayChange::Only { paths } => paths.iter().find(|path| path.ends_with('/')),
        _ => None,
    };
    let folder = folder.map_or("", |folder| folder);
    let list = json!({ "folder": folder.trim_end_matches('/') });
    let before = brief.before.as_ref();
    let (names, answer) = match before.and_then(|before| before.answered.last()) {
        Some((_, answer)) => (None, Some(answer.clone())),
        None => {
            say(
                desk,
                "This is a practice run. No model takes part: I follow a script that shows how \
                 an agent works on a copy of your project.",
            )
            .await;
            let all = call("list_files", json!({})).await?.text;
            let first = first_file(brief, &all);
            if let Some(path) = first {
                call("read_file", json!({ "path": path })).await?;
            }
            let names = match folder {
                "" => all.clone(),
                _ => call("list_files", list.clone()).await?.text,
            };
            call("search", json!({ "text": "TODO" })).await?;
            say(
                desk,
                "I don't understand what I read. Next comes a question, so that you can see \
                 one.",
            )
            .await;
            let asked = call(
                "ask_person",
                json!({
                    "doing": "Showing what a run looks like. This is practice, not real work.",
                    "sentence": "This practice run ___.",
                    "path": first.unwrap_or_default(),
                    "line": if first.is_some() { line_in(brief) } else { 0 },
                    "found": [{ "says": "A made-up finding, to show how a guess looks." }],
                    "choices": [
                        {
                            "answer": "adds a small file to its copy",
                            "effect": "Then there is something to review, apply and undo.",
                            "edits": [{ "path": free(folder, &names, FILE), "new": TEXT }],
                        },
                        {
                            "answer": "changes nothing",
                            "effect": "It ends right after your answer.",
                        },
                    ],
                    "why_first": "you see more that way",
                    "waiting": "Only the end of this practice run. Nothing happens if you \
                                leave it.",
                }),
            )
            .await?;
            (Some(names), (!asked.refused).then_some(asked.text))
        }
    };
    let answered = |known: &str| {
        let answer = answer.as_ref();
        answer.is_some_and(|answer| answer.starts_with(known))
    };
    let adds = answered(&chose(0)) || answered(LEFT_TO_AGENT);
    let wordy = answer.is_some() && !adds && !answered(&chose(1));
    if wordy || before.is_some_and(|before| before.words.is_some()) {
        say(desk, WORDLESS).await;
    }
    let mut steps = before.iter().flat_map(|before| &before.steps);
    let quiet = format!("{folder}{UNSAID}");
    let unsaid = |path: &Option<String>| path.as_ref().is_some_and(|p| p.starts_with(&quiet));
    if adds && !steps.any(|step| unsaid(&step.path)) {
        let names = match names {
            Some(names) => names,
            None => call("list_files", list).await?.text,
        };
        let path = free(folder, &names, UNSAID);
        call("write_file", json!({ "path": path, "text": UNSAID_TEXT })).await?;
    }

    let mut end = json!({
        "report": REPORT,
        "not_done": [{
            "says": "Your task",
            "why": "This was a practice run. No model took part, so nobody understood it.",
        }],
    });
    let list = call("finish", end.clone()).await?.text;
    let places = list.lines().filter_map(|line| line.split_once(". "));
    let own = format!("{folder}{FILE}");
    let said = places.filter(|(_, file)| file.starts_with(&own) && !file.starts_with(&quiet));
    let said: Vec<usize> = said.filter_map(|(place, _)| place.parse().ok()).collect();
    end["sentences"] = json!([{
        "says": "The project has a small file from a practice run.",
        "was": "There was no such file.",
        "note": "It does nothing. You can delete it at any time.",
        "places": said,
    }]);
    call("finish", end).await?;
    Some(())
}

/// The first path of this kind in a folder that isn't taken.
fn free(folder: &str, names: &str, name: &str) -> String {
    let taken = |file: &String| names.lines().any(|line| line.eq_ignore_ascii_case(file));
    let numbered = (2..).map(|n| format!("{name}-{n}.md"));
    let mut files = std::iter::once(format!("{name}.md")).chain(numbered);
    let file = files.find(|file| !taken(file)).unwrap_or_default();
    format!("{folder}{file}")
}
