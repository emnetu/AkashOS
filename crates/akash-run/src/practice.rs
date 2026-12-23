//! An agent that needs no model. It follows a script, or shows what a run looks like.
//!
//! It uses the same tools as a model and gets the same refusals. It never pretends to have
//! understood anything, and the service calls every one of its runs a practice run.

use std::time::Duration;

use akash_proto::{PracticeStep, RunAgent};
use serde_json::{Value, json};
use tokio::time::sleep;

use crate::{Agent, Brief, Desk, Error, Result};

const WORD: Duration = Duration::from_millis(40);
const STEPS: usize = 500;
const WAIT_MS: u32 = 600_000;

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
        // Every tool it used counts, also one that was refused.
        let mut done = brief.before.map_or(0, |before| before.calls);
        for step in &self.script {
            if done > 0 {
                done -= u32::from(matches!(step, PracticeStep::Use { .. }));
                continue;
            }
            match step {
                PracticeStep::Say { text } => say(&desk, text).await,
                PracticeStep::Wait { ms } => sleep(Duration::from_millis((*ms).into())).await,
                PracticeStep::Use { tool, input } => {
                    if desk.call(tool, input.clone()).await.over {
                        return Ok(());
                    }
                }
            }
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
        (!answer.over).then_some(answer.text)
    };
    let answer = match &brief.before {
        Some(before) => before.answer.clone(),
        None => {
            say(
                desk,
                "This is a practice run. No model takes part: I follow a script that shows how \
                 an agent works on a copy of your project.",
            )
            .await;
            let names = call("list_files", json!({})).await?;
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
            call(
                "ask_person",
                json!({
                    "doing": "Showing what a run looks like. This is practice, not real work.",
                    "question": "Should this practice run add a small file to its copy?",
                    "path": readme.unwrap_or_default(),
                    "line": usize::from(readme.is_some()),
                    "choices": [
                        {
                            "answer": "Add a file",
                            "effect": "practice-run.md is added to the copy, so there is \
                                       something to review, apply and undo.",
                        },
                        {
                            "answer": "Change nothing",
                            "effect": "The practice run ends without a change.",
                        },
                    ],
                    "waiting": "Only the end of this practice run.",
                }),
            )
            .await?
        }
    };
    if answer.starts_with(&chose(0)) {
        call(
            "write_file",
            json!({
                "path": "practice-run.md",
                "text": "# Practice run\n\nA practice run of AkashOS added this file. No model \
                         took part.\nYou can undo it or delete it.\n",
            }),
        )
        .await?;
    } else if !answer.starts_with(&chose(1)) {
        say(
            desk,
            "I follow a script and can't understand an answer in words, so I change nothing.",
        )
        .await;
    }
    call(
        "finish",
        json!({
            "report": "This was a practice run. No model took part, so there is no work to \
                       judge. The list of changes shows what was added, if anything was.",
        }),
    )
    .await?;
    Some(())
}

/// How the answer to a question begins when the person took one of the choices.
pub(crate) fn chose(choice: usize) -> String {
    format!("The person chose answer {}: ", choice + 1)
}
