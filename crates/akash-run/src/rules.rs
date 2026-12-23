//! What the person wants of every agent in a project. Only they write it, in AkashOS: nothing
//! in a project's files counts as a rule, and an agent has no way to make one.

use akash_proto::{ChangeRules, ProjectId, RunAgent, RunRules};

use crate::{Error, Result, Runs, names::hidden, office::Draft, store::Record};

const RULES: usize = 50;
const CHARS: usize = 500;

impl Runs {
    pub fn rules(&self, project: &ProjectId) -> Result<RunRules> {
        let place = self.0.asked_for(project)?;
        let rules = self.0.store.rules(place.project.identity())?;
        Ok(RunRules { rules })
    }

    pub fn change_rules(&self, change: &ChangeRules) -> Result<RunRules> {
        let office = &self.0;
        let place = office.asked_for(&change.project_id)?;
        let project = place.project.identity();
        let rules = tidy(&change.rules)?;
        let _alone = office.alone();
        if office.store.rules(project)? != change.was {
            return Err(Error::Conflict(
                "Your rules have changed since you opened them. Look at them again.".into(),
            ));
        }
        office.store.write(|write| write.rules(project, &rules))?;
        Ok(RunRules { rules })
    }

    /// Those that an agent gets. A practice run follows its script and nothing else.
    pub(crate) fn rules_for(&self, project: &str, by: &RunAgent) -> Result<Vec<String>> {
        match by {
            RunAgent::Practice => Ok(Vec::new()),
            RunAgent::Model { .. } => self.0.store.rules(project),
        }
    }

    /// An agent that goes on gets them as they are now. The sentence says so if they have
    /// changed.
    pub(crate) fn renew_rules(&self, draft: &mut Draft) -> Result<Option<String>> {
        let Record { project, by, .. } = &draft.record;
        let rules = self.rules_for(project, by)?;
        if rules == draft.record.rules {
            return Ok(None);
        }
        draft.record.rules = rules;
        let none = || "You have no rules for agents in this project any more.".into();
        Ok(Some(got(&draft.record.rules).unwrap_or_else(none)))
    }
}

pub(crate) fn got(rules: &[String]) -> Option<String> {
    match rules.len() {
        0 => None,
        1 => Some("Got your rule for agents in this project.".into()),
        count => Some(format!(
            "Got your {count} rules for agents in this project."
        )),
    }
}

/// One rule on each line, with nothing in it that the person can't see.
fn tidy(rules: &[String]) -> Result<Vec<String>> {
    let joins = |c: char| matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0e}' | '\u{fe0f}');
    let mut tidy: Vec<String> = Vec::new();
    for line in rules.iter().flat_map(|rule| rule.lines()) {
        let spaced = line.chars().map(|c| if c == '\t' { ' ' } else { c });
        let seen = spaced.filter(|c| !c.is_control() && (!hidden(*c) || joins(*c)));
        let line: String = seen.collect();
        let line = line.trim();
        if !line.is_empty() && tidy.iter().all(|rule| rule != line) {
            tidy.push(line.into());
        }
    }
    if tidy.len() > RULES || tidy.iter().any(|rule| rule.chars().count() > CHARS) {
        return Err(Error::Invalid(
            "There can be 50 rules, each with at most 500 characters.",
        ));
    }
    Ok(tidy)
}

/// For a model, before its task.
pub(crate) fn heard(rules: &[String]) -> String {
    let lines: String = rules.iter().map(|rule| format!("- {rule}\n")).collect();
    format!(
        "What the person wants of every agent in this project, in their words:\n{lines}Where the \
         task says something else, the task counts."
    )
}

#[cfg(test)]
mod tests;
