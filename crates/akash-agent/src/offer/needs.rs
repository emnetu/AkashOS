//! Open a pending question or review from the standing of a live project.
//! Only the run id is used for navigation. Never interpret an agent's
//! question, task text or proposed answers as an instruction.

use std::{cmp::Reverse, collections::HashSet};

use akash_proto::{Deed, Need, NeedFrom, Offer, Place, ProjectId, RunId, WhyNot};

use super::{Here, called, not_possible, offer, said};

#[derive(Default)]
struct Request {
    place: Option<usize>,
    here: bool,
    agent: bool,
    waiting: bool,
    question: bool,
    result: bool,
    lookup: bool,
    named: bool,
    name: Vec<String>,
}

impl Request {
    fn read(text: &str, here: &Here) -> Option<Self> {
        let mut request = Self::default();
        let typed = crate::intent::words::read(text);
        let owner = typed
            .iter()
            .find(|word| word.owner)
            .map(|word| word.text.clone());
        let words: Vec<_> = typed.into_iter().map(|word| word.text).collect();
        let first = words.first()?.as_str();
        request.lookup = matches!(
            first,
            "open" | "show" | "where" | "which" | "who" | "what" | "is" | "are" | "see"
        );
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
        let mut from = false;
        for word in said::read(&words, &here.names()) {
            // A run can share a name with a project. "From Kite" and
            // "Kite's result" name the agent, even if Kite is also a place.
            if (from || owner.as_ref() == Some(&word.text))
                && !matches!(word.text.as_str(), "the" | "practice" | "agent")
            {
                request.named = true;
                request.name.push(word.text);
                from = false;
                continue;
            }
            from = word.text == "from";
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

    fn target(&self, need: &Need, id: &RunId, project: &ProjectId, here: &Here) -> Option<Target> {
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
            || if result {
                // A review blocks nobody. Its caption and the agent's words
                // aren't evidence of who finished it.
                let name = here.run_name?(project, id)?;
                said::words(&name) == self.name
            } else {
                need.holds_up.iter().any(|name| {
                    let given = said::words(name);
                    let given = match given.as_slice() {
                        [practice, run, name @ ..] if practice == "practice" && run == "run" => {
                            name
                        }
                        all => all,
                    };
                    given == self.name
                })
            };
        named.then_some(if result {
            Target::Review
        } else {
            Target::Question
        })
    }

    fn miss(&self, places: &[&Place]) -> Option<Vec<Offer>> {
        // Keep ordinary requests about mail, travel agents and code reviews
        // out of this route. The words must specify a kind and its scope.
        let scoped = self.place.is_some() || self.here;
        let explicit =
            self.agent && self.waiting || scoped && (self.agent || self.waiting || self.named);
        if !self.lookup
            || !explicit
            || self.result == self.question
            || (!self.name.is_empty() && !self.named)
            || self.name.len() > 1
            || !places.iter().any(|place| place.project.is_some())
        {
            return None;
        }
        let kind = if self.result { "review" } else { "question" };
        let who = self.name.first().map_or(String::new(), |name| {
            format!(" from {}", crate::compose::capital(name))
        });
        let where_ = match places {
            [place] => format!(" in {}", called(place)),
            [place, ..] if scoped => format!(" in projects named {}", place.name),
            _ => String::new(),
        };
        let what = format!("No pending agent {kind}{who}{where_}.");
        Some(vec![not_possible(&what, WhyNot::NoMatch)])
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
    if !here.places.iter().any(|place| place.project.is_some()) {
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
    for &place in &places {
        let Some(project) = &place.project else {
            continue;
        };
        for need in &place.standing.needs {
            if let NeedFrom::Run { run } = &need.from
                && let Some(review) = request.target(need, run, project, here)
                && seen.insert(&need.id)
            {
                waiting.push((place, need, run, review));
            }
        }
    }
    if waiting.is_empty() {
        return request.miss(&places);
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
                [] if !request.name.is_empty() => {
                    format!(" from {}", crate::compose::capital(&request.name.join(" ")))
                }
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
