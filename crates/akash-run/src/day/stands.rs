//! How the projects of the day stand. The same code says it as for real runs; the day only
//! knows better what helps.

use akash_proto::{Deed, NeedFrom, Offer, Pace, ProjectId, RunAudience, Standing};

use super::{scene::Scene, told::Agent};
use crate::standing;

impl Scene {
    pub fn standing(&self, project: &ProjectId) -> Option<Standing> {
        let mut runs = self.runs();
        runs.retain(|run| run.project_id.as_ref() == Some(project));
        let pulls = self.pull_requests(project);
        let Some(mut standing) = standing::standing(runs) else {
            let mut needs = Vec::new();
            pulls.add_needs(&mut needs);
            return (!pulls.mine.is_empty()).then_some(Standing {
                line: pulls.line,
                since_ms: None,
                pace: Pace::Quiet,
                needs,
            });
        };
        for need in &mut standing.needs {
            let NeedFrom::Run { run } = &need.from else {
                continue;
            };
            let Some(agent) = self.story.agent(&run.0) else {
                continue;
            };
            let stuck = self.run(run).is_some_and(|run| run.stuck.is_some());
            if !stuck {
                let mut held = self.held_up(agent);
                held.retain(|name| !need.holds_up.contains(name));
                need.holds_up.extend(held);
            } else if let Some(help) = help(agent) {
                need.offers.insert(0, help);
            } else {
                // It has done its part, so there is nothing to stop.
                need.offers.clear();
            }
        }
        pulls.add_needs(&mut standing.needs);
        Some(standing)
    }

    /// Who else can't go on without an answer.
    fn held_up(&self, asks: &Agent) -> Vec<String> {
        let question = asks.question.iter();
        let held = question.flat_map(|question| &question.holds_up);
        let held = held.filter_map(|held| self.story.agent(&held.agent.0));
        held.map(|agent| agent.name.clone()).collect()
    }
}

/// Words that get it going again. They only help whoever still tries.
fn help(agent: &Agent) -> Option<Offer> {
    let stuck = agent.stuck.as_ref()?;
    stuck.same_line.as_ref()?;
    Some(Offer {
        label: format!("Tell {}", agent.name),
        effect: format!("It hears this with its next step: “{}”", stuck.would_help),
        way_back: true,
        deed: Deed::SayToRuns {
            to: RunAudience::Runs {
                runs: vec![agent.id.clone()],
            },
            text: stuck.would_help.clone(),
        },
    })
}
