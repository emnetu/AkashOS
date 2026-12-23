//! The service identifies a shared decision. Each agent still gets an answer
//! to its own version.

use std::cmp::Reverse;

use akash_proto::{QuestionId, QuestionState, Run, RunAnswer, RunReply, RunState};
use leptos::prelude::*;

use super::{Asked, Crew, question};
use crate::world::keys;

fn open(run: &Run) -> bool {
    run.state == RunState::NeedsYou
        && run
            .question
            .as_ref()
            .is_some_and(|q| q.state == QuestionState::Open)
}

fn same(a: &Run, b: &Run) -> bool {
    let (Some(left), Some(right)) = (&a.question, &b.question) else {
        return false;
    };
    !left.cause.is_empty()
        && left.cause == right.cause
        && a.project_id.is_some()
        && a.project_id == b.project_id
        && left.outdated.is_empty()
        && right.outdated.is_empty()
}

pub(super) fn waiting(runs: &[Run]) -> Vec<Vec<&Run>> {
    let mut asking: Vec<_> = runs.iter().filter(|run| open(run)).collect();
    asking.sort_by_key(|run| run.question.as_ref().map(|q| q.asked_ms));
    let mut groups: Vec<Vec<&Run>> = Vec::new();
    for run in asking {
        match groups.iter_mut().find(|group| same(group[0], run)) {
            Some(group) => group.push(run),
            None => groups.push(vec![run]),
        }
    }
    groups.sort_by_key(|group| Reverse(group.len()));
    groups
}

/// A late arrival must not become a recipient of words already being typed.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Group {
    pub lead: Asked,
    also: Vec<(Asked, QuestionId)>,
}

impl Group {
    pub fn for_question(runs: &[Run], asked: Asked) -> Self {
        let Some(group) = waiting(runs)
            .into_iter()
            .find(|all| all.iter().any(|r| Asked::of(r).as_ref() == Some(&asked)))
        else {
            return Self {
                lead: asked,
                also: Vec::new(),
            };
        };
        Self {
            lead: Asked::of(group[0]).expect("a group has a question"),
            also: group[1..]
                .iter()
                .filter_map(|r| Some((Asked::of(r)?, r.question.as_ref()?.question_id.clone())))
                .collect(),
        }
    }

    pub fn members(&self) -> impl Iterator<Item = &Asked> {
        std::iter::once(&self.lead).chain(self.also.iter().map(|(other, _)| other))
    }

    pub fn count(&self) -> usize {
        1 + self.also.len()
    }

    fn replies(
        &self,
        runs: &[Run],
        revision: QuestionId,
        reply: RunReply,
    ) -> Option<Vec<RunAnswer>> {
        let lead = runs.iter().find(|r| r.run_id == self.lead.run)?;
        let all = std::iter::once((&self.lead, &revision))
            .chain(self.also.iter().map(|(other, id)| (other, id)));
        all.map(|(asked, id)| {
            let run = runs.iter().find(|r| r.run_id == asked.run)?;
            let answer = RunAnswer {
                run_id: asked.run.clone(),
                question_id: id.clone(),
                answer: reply.clone(),
            };
            (open(run)
                && (asked == &self.lead || same(lead, run))
                && question::valid(asked.find(runs)?, &answer))
            .then_some(answer)
        })
        .collect()
    }

    pub fn answer(&self, crew: Crew, revision: QuestionId, reply: RunReply) {
        let replies = crew
            .runs
            .with_untracked(|runs| self.replies(runs, revision, reply));
        let Some(replies) = replies else {
            crew.world.trouble(format!(
                "The question changed. Nothing was sent. Press {} to look again.",
                keys::called("F8")
            ));
            return;
        };
        for answer in replies {
            crew.answer(answer);
        }
    }
}

pub(super) fn others(crew: Crew, group: &Group) -> AnyView {
    if group.count() == 1 {
        return ().into_any();
    }
    let clock = crew.clock();
    let rows = group
        .members()
        .cloned()
        .map(|asked| {
            let now = Memo::new(move |_| {
                crew.runs.with(|all| {
                    let run = all.iter().find(|r| r.run_id == asked.run)?;
                    let q = asked.find(all)?;
                    let when = match &q.state {
                        QuestionState::Open => format!("since {}", clock.stamp(q.asked_ms)),
                        QuestionState::LookingAgain { .. } => "looking again".into(),
                        QuestionState::Withdrawn { why, .. } => why.clone(),
                        QuestionState::Found { place, .. } => {
                            format!("found it itself: {}, line {}", place.path, place.line)
                        }
                        QuestionState::Answered {
                            used: Some(place), ..
                        } => {
                            format!("in its copy: {}, line {}", place.path, place.line)
                        }
                        QuestionState::Answered {
                            read_ms: Some(at), ..
                        } => format!("read at {}", clock.stamp(*at)),
                        QuestionState::Answered { .. } => "not read yet".into(),
                    };
                    Some((
                        crew.name(run),
                        run.task.clone(),
                        clock.stamp(run.started_ms),
                        q.doing.0.clone(),
                        q.waiting.0.clone(),
                        when,
                    ))
                })
            });
            view! {
                <li>{move || match now.get() {
                    Some((name, task, began, doing, waiting, when)) => view! {
                        <strong>{name}</strong> " " <small>{when}</small>
                        <q dir="auto">{doing}</q>
                        {crew.sample.is_none().then(|| view! {
                            <p>"At " {began} " you said: " <bdi>{task}</bdi></p>
                            <q dir="auto">{waiting}</q>
                        })}
                    }.into_any(),
                    None => "That question isn’t here any more.".into_any(),
                }}</li>
            }
        })
        .collect_view();
    view! {
        <div class="w-agents-block">
            <strong>"Who needs to know, and since when"</strong>
            <ul class="w-agents-who">{rows}</ul>
        </div>
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::agents::sample;

    #[test]
    fn three_copies_one_cause_but_lookalikes_or_stale_questions_never_join() {
        let mut runs = sample::twelve();
        assert_eq!(waiting(&runs).iter().map(Vec::len).collect::<Vec<_>>(), [3]);
        runs[1].question.as_mut().unwrap().cause = "another cause".into();
        assert_eq!(
            waiting(&runs).iter().map(Vec::len).collect::<Vec<_>>(),
            [2, 1]
        );
        runs[2]
            .question
            .as_mut()
            .unwrap()
            .outdated
            .push("prices.toml".into());
        assert_eq!(waiting(&runs).len(), 3);
        for r in &mut runs {
            if let Some(q) = &mut r.question {
                q.cause.clear();
                q.outdated.clear();
            }
        }
        assert_eq!(waiting(&runs).len(), 3);
    }

    #[test]
    fn one_press_names_each_version_and_a_changed_recipient_invalidates_it() {
        let mut runs = sample::twelve();
        let group = Group::for_question(&runs, Asked::of(&runs[2]).unwrap());
        let id = runs[0].question.as_ref().unwrap().question_id.clone();
        let answers = group.replies(&runs, id.clone(), RunReply::Agent).unwrap();
        assert_eq!(answers.len(), 3);
        for (answer, run) in answers.iter().zip(&runs) {
            assert_eq!(answer.run_id, run.run_id);
            assert_eq!(
                answer.question_id,
                run.question.as_ref().unwrap().question_id
            );
        }
        runs[2].question.as_mut().unwrap().question_id = QuestionId("revised".into());
        assert!(group.replies(&runs, id, RunReply::Agent).is_none());
    }
}
