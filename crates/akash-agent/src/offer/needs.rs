//! Open a pending question or review from the standing of a live project.
//! Only the run id is used for navigation. Never interpret an agent's
//! question, task text or proposed answers as an instruction.

use std::{cmp::Reverse, collections::HashSet};

use akash_proto::{Deed, Need, NeedFrom, Offer, RunId};

use super::{Here, called, offer, said};

#[derive(Default)]
struct Request {
    place: Option<usize>,
    here: bool,
    agent: bool,
    waiting: bool,
    question: bool,
    result: bool,
    name: Vec<String>,
}

impl Request {
    fn read(text: &str, here: &Here) -> Option<Self> {
        let mut request = Self::default();
        let words = said::words(text);
        let first = words.first()?.as_str();
        if matches!(
            first,
            "start"
                | "run"
                | "prepare"
                | "assign"
                | "ask"
                | "tell"
                | "send"
                | "stop"
                | "i"
                | "we"
                | "need"
        ) {
            return None;
        }
        for word in said::read(&words, &here.names()) {
            if let Some(place) = word.place {
                if request.place.replace(place).is_some() {
                    return None;
                }
                continue;
            }
            match word.text.as_str() {
                "here" => request.here = true,
                "agent" | "agents" | "practice" | "run" | "runs" => request.agent = true,
                "waiting" | "waits" | "needs" | "need" | "pending" => request.waiting = true,
                "blocked" | "blocking" | "stuck" => {
                    request.waiting = true;
                    request.question = true;
                }
                "question" | "questions" | "answer" | "decision" | "input" => {
                    request.question = true
                }
                "review" | "reviews" | "result" | "results" | "finished" => request.result = true,
                "not" | "never" | "cancel" | "approve" | "apply" | "reject" | "yes" | "no" => {
                    return None;
                }
                "where" | "which" | "who" | "what" | "why" | "is" | "are" | "does" | "show"
                | "open" | "see" | "go to" | "take" | "the" | "an" | "a" | "my" | "me" | "i"
                | "for" | "from" | "to" | "in" | "on" | "of" | "this" | "project" | "next"
                | "still" | "right" | "now" | "please" => {}
                _ => request.name.push(word.text),
            }
        }
        if request.here && request.place.is_some() {
            return None;
        }
        let scoped = request.agent
            || request.place.is_some()
            || request.here
            || !request.name.is_empty()
            || words.iter().any(|word| word == "next");
        let specific = request.question || request.result;
        (scoped && (specific || request.waiting) || specific && request.waiting).then_some(request)
    }

    fn target(&self, need: &Need, id: &RunId) -> Option<Target> {
        let result = need
            .offers
            .iter()
            .any(|o| matches!(&o.deed, Deed::ReviewRun {run} if run == id));
        let question = !need.holds_up.is_empty()
            && match need.offers.as_slice() {
                // Runs::standing omits shortcuts for free-text and outdated
                // questions. It identifies both by the run and the positive
                // sequence number assigned when the question was first asked.
                [] => need
                    .id
                    .strip_prefix(&format!("run:{}:", id.0))
                    .is_some_and(|first| first.parse::<std::num::NonZeroU32>().is_ok()),
                choices => choices
                    .iter()
                    .all(|o| matches!(&o.deed, Deed::AnswerRun {run, ..} if run == id)),
            };
        if !question && !result || self.result != self.question && self.result != result {
            return None;
        }
        let named = self.name.is_empty()
            || need.holds_up.iter().any(|name| {
                let given = said::words(name);
                let given = match given.as_slice() {
                    [practice, run, name @ ..] if practice == "practice" && run == "run" => name,
                    all => all,
                };
                given == self.name
            });
        named.then_some(if result {
            Target::Review
        } else {
            Target::Question
        })
    }
}

enum Target {
    Review,
    Question,
}

/// Even if nobody is waiting, this is a question about agents. The
/// project's files cannot tell us whether an agent is blocked.
pub(super) fn about_runs(text: &str, here: &Here) -> bool {
    text.split_whitespace()
        .any(|word| word.eq_ignore_ascii_case("agent") || word.eq_ignore_ascii_case("agents"))
        && Request::read(text, here).is_some_and(|r| r.agent && (r.waiting || r.name.is_empty()))
}

pub(super) fn offers(text: &str, here: &Here) -> Option<Vec<Offer>> {
    if !here
        .places
        .iter()
        .any(|place| place.project.is_some() && !place.standing.needs.is_empty())
    {
        return None;
    }
    let request = Request::read(text, here)?;
    let places = if request.place.is_some() || request.here {
        here.meant(request.place)
    } else {
        here.places.iter().collect()
    };
    let mut seen = HashSet::new();
    let mut waiting = vec![];
    for place in places.into_iter().filter(|p| p.project.is_some()) {
        for need in &place.standing.needs {
            if let NeedFrom::Run { run } = &need.from
                && let Some(review) = request.target(need, run)
                && seen.insert(&need.id)
            {
                waiting.push((place, need, run, review));
            }
        }
    }
    if waiting.is_empty() {
        return None;
    }
    // Same order as the flag, with an explicit project taking precedence.
    waiting.sort_by_key(|(_, need, ..)| {
        (
            need.by_ms.unwrap_or(i64::MAX),
            Reverse(need.holds_up.len()),
            need.since_ms,
        )
    });
    let total = waiting.len();
    let lines = waiting
        .into_iter()
        .enumerate()
        .map(|(i, (place, need, run, review))| {
            let (what, effect) = match review {
                Target::Review => ("result", "Shows the agent’s work. Nothing is applied."),
                Target::Question => (
                    "question",
                    "Shows the question. You choose whether to answer.",
                ),
            };
            let which = match need.holds_up.as_slice() {
                [one] if akash_cards::plain_text(one, 40) => format!(" from “{one}”"),
                _ if total == 1 => String::new(),
                _ => format!(" {}", i + 1),
            };
            offer(
                format!("Open agent {what}{which} in {}", called(place)),
                effect,
                Deed::ReviewRun { run: run.clone() },
            )
        });
    Some(lines.take(super::MOST_OFFERS).collect())
}
