//! Agents on the person's own sign-ins. What an agent can do is up to `akash-run`: from
//! here it only gets a model's words and calls, and the model only gets what it answers.

use std::{sync::Arc, time::Duration};

use akash_proto::{ProviderId, RunAgent};
use akash_run::{Brief, Desk};
#[cfg(feature = "test-hooks")]
use serde_json::{Value, json};

use super::{Problem, copilot, status, talk, vault::Access};
use crate::Agent;

/// How long a model may stay silent. Writing a long file shows as signs of life.
pub(super) const SILENCE: Duration = Duration::from_secs(300);

/// The models that can work on a project, as the person is signed in right now.
pub struct Workers(Arc<Agent>);

impl Workers {
    pub fn new(agent: Arc<Agent>) -> Self {
        Self(agent)
    }
}

impl akash_run::Agents for Workers {
    fn find(&self, provider: ProviderId) -> Result<Arc<dyn akash_run::Agent>, String> {
        let agent = &self.0;
        if !provider.works_on_projects() {
            let name = label(provider);
            return Err(format!("{name} can't work on a project yet."));
        }
        #[cfg(feature = "test-hooks")]
        if agent.providers.project_test {
            return Ok(Arc::new(ProjectTest));
        }
        let access = Access::load(&agent.fs, agent.kernel.as_ref(), provider);
        let access = access.and_then(|access| access.ok_or(Problem::Missing));
        let access = access.map_err(|problem| why(provider, problem))?;
        Ok(Arc::new(Worker {
            agent: agent.clone(),
            provider,
            model: access.model(provider).into(),
        }))
    }
}

#[cfg(feature = "test-hooks")]
pub(super) struct ProjectTest;

#[cfg(feature = "test-hooks")]
impl ProjectTest {
    pub(super) const NAME: &str = "Local test stand-in (no model)";

    pub(super) fn enabled() -> Result<bool, String> {
        match std::env::var_os("AKASH_TEST_PROJECT_AGENT") {
            None => Ok(false),
            Some(value) if value == "1" => Ok(true),
            _ => Err("Set AKASH_TEST_PROJECT_AGENT to 1 or leave it unset.".into()),
        }
    }

    async fn line(desk: &Desk, path: &str, expected: &str) -> Result<Option<u32>, String> {
        let read = desk.call("read_file", json!({ "path": path })).await;
        if read.over {
            return Ok(None);
        }
        if read.refused {
            return Err(format!("The local test stand-in couldn't read {path}."));
        }
        let line = read
            .text
            .lines()
            .filter_map(|row| row.split_once('\t'))
            .find(|(_, text)| *text == expected)
            .and_then(|(number, _)| number.parse().ok())
            .ok_or_else(|| format!("{path} doesn't have the line the local test expects."))?;
        Ok(Some(line))
    }

    async fn readme(brief: &Brief, desk: &Desk) -> Result<(), String> {
        const PATH: &str = "README.md";
        const OLD: &str = "Teh river is quiet.";
        const NEW: &str = "The river is quiet.";

        let before = brief.before.as_ref();
        let changed = before.is_some_and(|before| {
            before.steps.iter().any(|step| {
                step.kind == akash_proto::RunStepKind::Changed && step.path.as_deref() == Some(PATH)
            })
        });
        let Some(line) = Self::line(desk, PATH, if changed { NEW } else { OLD }).await? else {
            return Ok(());
        };
        if !changed {
            let edit = json!({ "path": PATH, "old": OLD, "new": NEW });
            let edited = desk.call("edit_file", edit).await;
            if edited.over {
                return Ok(());
            }
            if edited.refused {
                return Err("The local test stand-in couldn't edit README.md in its copy.".into());
            }
        }
        let answer = match before.and_then(|b| b.answered.last()) {
            Some((_, answer)) => answer.clone(),
            None => {
                let question = json!({
                    "doing": "I changed 'Teh' to 'The' in my copy of README.md.",
                    "sentence": "Quote the original line in the review: ___.",
                    "path": PATH, "line": line,
                    "choices": [
                        { "answer": "yes", "effect": "I'll include the original line." },
                        { "answer": "no", "effect": "I'll quote only the corrected line." }
                    ],
                    "waiting": "I'll wait for your answer before handing over the correction."
                });
                let reply = desk.call("ask_person", question).await;
                if reply.over {
                    return Ok(());
                }
                if reply.refused {
                    return Err("The local test stand-in couldn't ask about the correction.".into());
                }
                reply.text
            }
        };
        desk.heard();
        let quote = answer
            .split_once(": ")
            .is_some_and(|(_, words)| words.trim_end_matches('.').eq_ignore_ascii_case("yes"));
        let report = format!("{PATH} now says \u{201c}{NEW}\u{201d}");
        let end = json!({
            "report": report,
            "sentences": [{ "says": report, "was": if quote { OLD } else { "" }, "places": [1] }]
        });
        Self::finish(desk, end).await
    }

    async fn finish(desk: &Desk, answer: Value) -> Result<(), String> {
        let mut done = desk.call("finish", answer.clone()).await;
        if !done.over && !done.refused {
            done = desk.call("finish", answer).await;
        }
        if done.refused || !done.over {
            return Err("The local test stand-in couldn't hand over its answer.".into());
        }
        Ok(())
    }

    async fn talk(desk: &Desk) -> ! {
        let words = "This local test will keep talking until you stop it.";
        loop {
            for word in words.split_inclusive(' ') {
                desk.saying(word);
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            }
            desk.said().await;
        }
    }
}

#[cfg(feature = "test-hooks")]
#[async_trait::async_trait]
impl akash_run::Agent for ProjectTest {
    fn by(&self) -> RunAgent {
        RunAgent::Model {
            provider: ProviderId::Copilot,
            model: Self::NAME.into(),
        }
    }

    async fn work(&self, brief: Brief, desk: Desk) -> Result<(), String> {
        let task = brief.task.to_ascii_lowercase();
        match task.trim_end_matches('.') {
            "keep talking until stopped" => Self::talk(&desk).await,
            "fix the typo in the readme" => return Self::readme(&brief, &desk).await,
            _ if brief.may_change == akash_proto::MayChange::Nothing
                && task.contains("timetable") => {}
            _ => return Err("The local test stand-in doesn't know this task.".into()),
        }
        let path = "crates/akash-figures/src/timetable.rs";
        let source = "const WORKDAY: (i64, i64) = (9, 17);";
        let Some(line) = Self::line(&desk, path, source).await? else {
            return Ok(());
        };
        let answer = json!({
            "report": "The timetable always includes 09:00 to 17:00.",
            "found": [{ "says": "WORKDAY fixes the minimum range.", "path": path, "line": line }]
        });
        Self::finish(&desk, answer).await
    }
}

struct Worker {
    agent: Arc<Agent>,
    provider: ProviderId,
    model: String,
}

#[async_trait::async_trait]
impl akash_run::Agent for Worker {
    fn by(&self) -> RunAgent {
        RunAgent::Model {
            provider: self.provider,
            model: self.model.clone(),
        }
    }

    async fn work(&self, brief: Brief, desk: Desk) -> Result<(), String> {
        let done = self.agent.work(self.provider, &brief, desk).await;
        done.map_err(|halt| halt.why(self.provider))
    }
}

/// Why an agent can't go on.
#[derive(Debug)]
pub(super) enum Halt {
    Problem(Problem),
    /// One sentence for the person.
    Because(String),
    /// The model doesn't want to.
    Declined,
    /// There is more to hear than the model can take in.
    TooLong,
    /// What the model said didn't arrive whole, twice in a row.
    CutOff,
    /// What came back contained the key that AkashOS sends along.
    Echoed,
}

impl Halt {
    fn why(self, provider: ProviderId) -> String {
        let name = label(provider);
        match self {
            Self::Problem(problem) => why(provider, problem),
            Self::Because(why) => why,
            Self::Declined => format!("{name} declined to go on with this task."),
            Self::TooLong => format!(
                "The conversation got too long for {name}. You can let it go on in a new one."
            ),
            Self::CutOff => {
                format!("What {name} wrote was cut off twice in a row. You can let it go on.")
            }
            Self::Echoed => format!(
                "What {name} wrote contained the key that AkashOS uses there, so it was stopped. \
                 None of that is kept."
            ),
        }
    }
}

impl From<Problem> for Halt {
    fn from(problem: Problem) -> Self {
        Self::Problem(problem)
    }
}

impl Agent {
    async fn work(&self, provider: ProviderId, brief: &Brief, desk: Desk) -> Result<(), Halt> {
        if provider == ProviderId::Copilot && self.pending_login().await?.is_some() {
            return Err(Problem::SignIn.into());
        }
        // Subscribe before reading the credential. Signing out stops an agent at once.
        let signed_out = self.providers.signed_out.of(provider).notified();
        let working = async {
            if provider != ProviderId::Copilot {
                return talk::work(self, provider, brief, desk).await;
            }
            let Access::Copilot(account) = self.access(provider).await? else {
                return Err(Problem::Method.into());
            };
            copilot::work(self.kernel.as_ref(), &account, brief, desk).await
        };
        tokio::select! {
            biased;
            _ = signed_out => Err(Problem::Disconnected.into()),
            done = working => done,
        }
    }
}

fn label(provider: ProviderId) -> String {
    status(provider, akash_proto::ProviderState::Disconnected).label
}

/// A run stays where it is and can go on later, so it needs other words than an answer
/// that never came.
fn why(provider: ProviderId, problem: Problem) -> String {
    let name = label(provider);
    match problem {
        Problem::Missing => format!("{name} isn't connected. Connect it first."),
        Problem::Disconnected => format!(
            "You disconnected {name} while it was at work. Connect it again to let it go on."
        ),
        Problem::SignIn | Problem::Expired | Problem::Unreadable | Problem::Storage => format!(
            "The saved connection to {name} doesn't work any more. Connect it again to let it go \
             on."
        ),
        Problem::Cli => {
            format!("AkashOS can't start the {name} program, or it is another version.")
        }
        Problem::Offline | Problem::Interrupted => {
            format!("The connection to {name} broke off. You can let it go on.")
        }
        Problem::Outage => format!("{name} is down for the moment. You can let it go on later."),
        Problem::Timeout => format!("{name} didn't answer for too long. You can let it go on."),
        Problem::RateLimit | Problem::PlanUnavailable => format!(
            "Your {name} account won't take more requests right now. You can let it go on later."
        ),
        Problem::Rejected => {
            format!("{name} refused the request. Check that your account may use this model.")
        }
        other => other.to_string(),
    }
}
