//! What stands on the buttons and under them: what the list knows about an act, put together
//! with what the service says it would do, and with what became of pressing it.

use akash_proto::{PullEffect, PullPlan, PullRequest};

use super::{
    acts::{Act, Does},
    says::{Part, own},
};

/// A button, and what stands under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub does: Does,
    pub label: String,
    /// The same while it is on its way.
    pub doing: String,
    pub says: Vec<Part>,
    pub can: Can,
}

impl Offer {
    /// What its button says now, and then what it says at another time.
    pub fn labels(&self) -> [&str; 2] {
        match self.can {
            Can::Sent => [&self.doing, &self.label],
            _ => [&self.label, &self.doing],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Can {
    Now,
    /// As soon as it is known what it would do.
    Soon,
    /// It was pressed, and nobody has confirmed it yet.
    Sent,
    No,
}

/// What the service says one of them would do.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub does: Does,
    /// The pull request as it was then.
    pub pull: PullRequest,
    pub says: Result<PullPlan, String>,
}

/// What became of a press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Went {
    Sent,
    /// Still on its way, for longer than usual.
    Slowly,
    Refused(String),
}

/// `stops` holds up everything at GitHub, whatever is known about this one.
pub fn offer(act: Act, stops: Option<&str>, plan: Option<&Plan>, went: Option<&Went>) -> Offer {
    let Act {
        does, label, doing, ..
    } = act;
    let no = |why: &str| (Can::No, vec![own(why)]);
    let (can, mut says) = match (plan, stops) {
        _ if act.waits => (Can::No, act.says),
        // Words for an agent have nothing to do with GitHub.
        _ if does == Does::SendBack => (Can::Now, act.says),
        (_, Some(why)) => no(why),
        // The way back came with the yes, and what an answer says isn't written yet.
        _ if matches!(does, Does::TakeBack | Does::Answer) => (Can::Now, act.says),
        (None, None) => (Can::Soon, act.says),
        (Some(plan), None) => match &plan.says {
            Err(why) => no(why),
            Ok(PullPlan {
                stops: Some(why), ..
            }) => no(why),
            Ok(would) => (Can::Now, does_what(would, &plan.pull)),
        },
    };
    let can = match went {
        None => can,
        Some(went @ (Went::Sent | Went::Slowly)) => {
            if *went == Went::Slowly {
                says = vec![own("Waiting for GitHub.")];
            }
            Can::Sent
        }
        // Its own field says that, beside the words.
        Some(Went::Refused(_)) if does == Does::Answer => can,
        // What it would do stays behind that, because the next press says yes to it.
        Some(Went::Refused(why)) => {
            says.insert(0, own(format!("{why} ")));
            can
        }
    };
    Offer {
        does,
        label,
        doing,
        says,
        can,
    }
}

/// Everything a yes does, in order, and how to take it back.
fn does_what(plan: &PullPlan, pull: &PullRequest) -> Vec<Part> {
    let mut parts = Vec::new();
    for PullEffect { says, about } in &plan.will {
        let says = says.trim_end_matches('.');
        let Some(about) = about else {
            parts.push(own(format!("{says}. ")));
            continue;
        };
        let name = match [&pull.into, &pull.branch].contains(&about) {
            true => Part::Code(about.0.clone()),
            false => Part::Name(about.0.clone()),
        };
        parts.extend([own(format!("{says} ")), name, own(". ")]);
    }
    parts.push(own(plan.way_back.clone()));
    parts
}

#[cfg(test)]
mod tests {
    use akash_proto::MergeWay;

    use super::super::samples::pull;
    use super::*;

    const MERGE: Does = Does::Merge(MergeWay::Squash);

    fn act(does: Does) -> Act {
        Act {
            does,
            label: "Merge 31".into(),
            doing: "Merging 31 …".into(),
            says: vec![own("What it does.")],
            waits: false,
        }
    }

    fn plan() -> Plan {
        let pull = pull(31);
        let effect = |says: &str, about| PullEffect {
            says: says.into(),
            about,
        };
        Plan {
            does: MERGE,
            says: Ok(PullPlan {
                seen: "a1".into(),
                will: vec![
                    effect("Adds its 3 commits as one to", Some(pull.into.clone())),
                    effect("Closes the issue.", None),
                ],
                writes: None,
                way_back: "A second pull request can take it back.".into(),
                stops: None,
            }),
            pull,
        }
    }

    /// Whether it can be pressed, and what stands under it.
    fn told(
        act: Act,
        stops: Option<&str>,
        plan: Option<&Plan>,
        went: Option<Went>,
    ) -> (Can, String) {
        let offer = offer(act, stops, plan, went.as_ref());
        let plain = |part: &Part| match part {
            Part::Own(text) => text.clone(),
            Part::Name(name) | Part::Code(name) => format!("<{name}>"),
        };
        (offer.can, offer.says.iter().map(plain).collect())
    }

    const WOULD: &str = "Adds its 3 commits as one to <main>. Closes the issue. \
                         A second pull request can take it back.";

    #[test]
    fn nothing_can_be_pressed_before_it_is_known_what_it_does() {
        let before = told(act(MERGE), None, None, None);
        assert_eq!(before, (Can::Soon, "What it does.".into()));
        let after = told(act(MERGE), None, Some(&plan()), None);
        assert_eq!(after, (Can::Now, WOULD.into()));
    }

    #[test]
    fn whatever_holds_it_up_stands_in_the_place_of_what_it_does() {
        let mut held = plan();
        if let Ok(plan) = &mut held.says {
            plan.stops = Some("Two people have to approve it.".into());
        }
        let no = |why: &str| (Can::No, why.to_owned());
        let held = told(act(MERGE), None, Some(&held), None);
        assert_eq!(held, no("Two people have to approve it."));

        let old = told(
            act(MERGE),
            Some("Once GitHub answers."),
            Some(&plan()),
            None,
        );
        assert_eq!(old, no("Once GitHub answers."));

        let waits = Act {
            waits: true,
            ..act(MERGE)
        };
        assert_eq!(told(waits, None, Some(&plan()), None), no("What it does."));
    }

    #[test]
    fn words_for_an_agent_wait_for_nothing_at_github() {
        let why = "Once GitHub answers.";
        let without_a_plan = |does, stops| told(act(does), stops, None, None).0;
        assert_eq!(without_a_plan(Does::SendBack, Some(why)), Can::Now);
        assert_eq!(without_a_plan(Does::TakeBack, None), Can::Now);
        assert_eq!(without_a_plan(Does::TakeBack, Some(why)), Can::No);
    }

    #[test]
    fn a_press_counts_once_and_one_that_was_refused_says_why() {
        let sent = offer(act(MERGE), None, Some(&plan()), Some(&Went::Sent));
        assert_eq!(sent.labels(), ["Merging 31 …", "Merge 31"]);
        let after = |went| told(act(MERGE), None, Some(&plan()), Some(went));
        assert_eq!(after(Went::Sent), (Can::Sent, WOULD.into()));
        let slow = (Can::Sent, "Waiting for GitHub.".to_owned());
        assert_eq!(after(Went::Slowly), slow);
        let refused = after(Went::Refused("It has a newer commit.".into()));
        assert_eq!(
            refused,
            (Can::Now, format!("It has a newer commit. {WOULD}"))
        );
    }
}
