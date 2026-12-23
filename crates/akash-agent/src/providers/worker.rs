//! Agents on the person's own sign-ins. What an agent can do is up to `akash-run`: from
//! here it only gets a model's words and calls, and the model only gets what it answers.

use std::sync::Arc;

use akash_proto::{ProviderId, RunAgent};
use akash_run::{Brief, Desk};

use super::{Problem, copilot, status, vault::Access};
use crate::Agent;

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
        if provider != ProviderId::Copilot {
            let name = label(provider);
            return Err(format!(
                "{name} can't work on a project yet. Copilot can, with a GitHub sign-in."
            ));
        }
        #[cfg(feature = "test-hooks")]
        if ProjectTest::enabled()? {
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
        use serde_json::json;

        if brief.may_change != akash_proto::MayChange::Nothing
            || !brief.task.to_ascii_lowercase().contains("timetable")
        {
            return Err("The local test stand-in only answers the timetable question.".into());
        }
        let path = "crates/akash-figures/src/timetable.rs";
        let read = desk.call("read_file", json!({ "path": path })).await;
        if read.over {
            return Ok(());
        }
        if read.refused {
            return Err("The local test stand-in couldn't read the timetable.".into());
        }
        let line = read.text.lines().find_map(|row| {
            let (number, text) = row.split_once('\t')?;
            (text == "const WORKDAY: (i64, i64) = (9, 17);").then_some(number)
        });
        let line = line
            .and_then(|number| number.parse::<u32>().ok())
            .ok_or("The timetable doesn't have the expected workday.")?;
        let answer = json!({
            "report": "The timetable always includes 09:00 to 17:00.",
            "found": [{ "says": "WORKDAY fixes the minimum range.", "path": path, "line": line }]
        });
        let done = desk.call("finish", answer).await;
        if done.refused || !done.over {
            return Err("The local test stand-in couldn't hand over its answer.".into());
        }
        Ok(())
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
        done.map_err(|halt| match halt {
            Halt::Problem(problem) => why(self.provider, problem),
            Halt::Because(why) => why,
        })
    }
}

/// Why an agent can't go on.
#[derive(Debug)]
pub(super) enum Halt {
    Problem(Problem),
    /// One sentence for the person.
    Because(String),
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
        let access = Access::load(&self.fs, self.kernel.as_ref(), provider)?;
        let Access::Copilot(account) = access.ok_or(Problem::Missing)? else {
            return Err(Problem::Method.into());
        };
        tokio::select! {
            biased;
            _ = signed_out => Err(Problem::Disconnected.into()),
            done = copilot::work(self.kernel.as_ref(), &account, brief, desk) => done,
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
        Problem::Missing => format!("Nobody is signed in to {name}. Sign in first."),
        Problem::Disconnected => {
            format!("You signed out of {name} while it was at work. Sign in to let it go on.")
        }
        Problem::SignIn | Problem::Expired | Problem::Unreadable | Problem::Storage => {
            format!("The sign-in to {name} doesn't work any more. Sign in again to let it go on.")
        }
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
