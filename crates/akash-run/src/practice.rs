//! An agent that needs no model. It follows a script, or shows what a run looks like.
//!
//! It uses the same tools as a model and gets the same refusals. It never pretends to have
//! understood anything, and the service calls every one of its runs a practice run.

use std::time::Duration;

use akash_proto::{PracticeStep, RunAgent};
use serde_json::{Value, json};
use tokio::time::sleep;

use crate::{
    Agent, Brief, Desk, Error, Result,
    question::{LEFT_TO_AGENT, chose},
};

const WORD: Duration = Duration::from_millis(40);
const STEPS: usize = 500;
const WAIT_MS: u32 = 600_000;

const FILE: &str = "\
# Practice run

A practice run of AkashOS added this file. No model took part.
You can undo it or delete it.
";

const REPORT: &str = "\
This was a practice run. No model took part, so there is no work to judge. The list of changes \
shows what was added, if anything was.";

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
            demonstrate(&brief, &desk).await;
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
                PracticeStep::Wait { ms } => sleep(Duration::from_millis((*ms).into())).await,
                PracticeStep::Use { tool, input } => {
                    if desk.call(tool, input.clone()).await.over {
                        return Ok(());
                    }
                    desk.heard();
                }
            }
        }
        if idle {
            desk.call("finish", json!({ "report": REPORT })).await;
        }
        Ok(())
    }
}

async fn say(desk: &Desk, text: &str) {
    for word in text.split_inclusive(char::is_whitespace) {
        desk.saying(word);
        sleep(WORD).await;
    }
    desk.said().await;
}

/// `None` when the run is over.
async fn demonstrate(brief: &Brief, desk: &Desk) -> Option<()> {
    let call = async |tool: &str, input: Value| {
        sleep(WORD * 10).await;
        let answer = desk.call(tool, input).await;
        desk.heard();
        (!answer.over).then_some(answer)
    };
    let before = brief.before.as_ref();
    let answer = match before.and_then(|before| before.answered.as_ref()) {
        Some((_, answer)) => Some(answer.clone()),
        None => {
            say(
                desk,
                "This is a practice run. No model takes part: I follow a script that shows how \
                 an agent works on a copy of your project.",
            )
            .await;
            let names = call("list_files", json!({})).await?.text;
            let readme = names
                .lines()
                .find(|name| name.eq_ignore_ascii_case("readme.md"));
            if let Some(path) = readme {
                call("read_file", json!({ "path": path })).await?;
            }
            call("search", json!({ "text": "TODO" })).await?;
            say(
                desk,
                "I don't understand what I read. Next comes a question, so that you can see \
                 one.",
            )
            .await;
            let file = (1..)
                .map(|n| match n {
                    1 => "practice-run.md".to_owned(),
                    _ => format!("practice-run-{n}.md"),
                })
                .find(|file| !names.lines().any(|name| name.eq_ignore_ascii_case(file)));
            let asked = call(
                "ask_person",
                json!({
                    "doing": "Showing what a run looks like. This is practice, not real work.",
                    "sentence": "This practice run ___.",
                    "path": readme.unwrap_or_default(),
                    "line": usize::from(readme.is_some()),
                    "found": [{ "says": "A made-up finding, to show how a guess looks." }],
                    "choices": [
                        {
                            "answer": "adds a small file to its copy",
                            "effect": "Then there is something to review, apply and undo.",
                            "edits": [{ "path": file, "new": FILE }],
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
            (!asked.refused).then_some(asked.text)
        }
    };
    let understood = [chose(0), chose(1), LEFT_TO_AGENT.into()];
    let wordy = answer.is_some_and(|answer| !understood.iter().any(|u| answer.starts_with(u)));
    if wordy || before.is_some_and(|before| before.words.is_some()) {
        say(desk, WORDLESS).await;
    }
    call("finish", json!({ "report": REPORT })).await?;
    Some(())
}
