//! Where everything is, and how it stands.
//!
//! A place is a project the person works on. It says in one sentence how it stands and,
//! if it needs them, offers the answer beside it. A place with nothing to say is quiet.

use std::cmp::Reverse;

use serde::{Deserialize, Serialize};

use crate::{Deed, Foreign, Offer, ProjectId, RunId, SampleDay, SessionId};

/// Stable across restarts, unlike a [`ProjectId`]. It never contains a path.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PlaceId(pub String);

/// `GET /api/world`
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct World {
    pub places: Vec<Place>,
    /// Where the person was looking last. `PUT /api/world/view`.
    pub view: Option<Viewpoint>,
    /// Set when everything here is invented.
    #[serde(default)]
    pub sample: Option<SampleDay>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub id: PlaceId,
    pub name: String,
    /// The folder it lies in, only while another place has the same name.
    #[serde(default)]
    pub hint: Option<String>,
    /// `None` when its folder wasn't granted this time. The place stays where it was.
    pub project: Option<ProjectId>,
    /// `None` until it has been put somewhere. The window then finds a clear spot and saves
    /// it with `PUT /api/world/place/{id}/spot`.
    pub spot: Option<Spot>,
    pub standing: Standing,
}

/// The middle of a place, in world units.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
}

/// What the window is centred on, in world units, and how close.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Viewpoint {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Standing {
    /// "Three files changed on main." Always from the service's own records. If an agent
    /// said it, the sentence says so.
    pub line: String,
    /// When that became true, if anybody knows.
    pub since_ms: Option<i64>,
    pub pace: Pace,
    /// The most urgent first.
    pub needs: Vec<Need>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pace {
    #[default]
    Quiet,
    /// An agent or a program is busy here.
    Working,
    /// Something failed, and it doesn't fix itself.
    Broken,
}

/// Something only the person can decide or do. It disappears when it no longer matters,
/// whether or not they answered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Need {
    /// The same for as long as it is the same question, so a window can keep its place.
    /// One cause is one need, even where it holds up several places: they share the id.
    pub id: String,
    /// "Copilot needs you to sign in again." It has to stand alone, so the one of a pull
    /// request begins with its number: "31 is ready. Every check passed."
    pub asks: String,
    pub since_ms: i64,
    /// When it is too late, or when something happens without an answer.
    pub by_ms: Option<i64>,
    /// Who or what can't go on, in words: "Kite", "the 09:00 release".
    pub holds_up: Vec<String>,
    pub from: NeedFrom,
    /// The first is the one to suggest. Never more than four.
    pub offers: Vec<Offer>,
}

impl Need {
    /// Sorts them by how urgent they are. There is one order for the whole window, so that the
    /// flag, `F8`, the list of needs and what happened meanwhile never disagree.
    ///
    /// What has a deadline comes first, the soonest of them. Then what holds up others, the most
    /// first, because an agent stands still until then. Then finished work that waits for a yes,
    /// and then the rest. Of two that are equal in all of this, the newest: whoever has just
    /// started an agent wants to see its result, and not one from this morning.
    pub fn urgency(&self) -> impl Ord + use<> {
        let deadline = self.by_ms.unwrap_or(i64::MAX);
        let holds_up = Reverse(self.holds_up.len());
        let newest = Reverse(self.since_ms);
        (deadline, holds_up, !self.is_finished_work(), newest)
    }

    /// Whether somebody has done what they were asked, and only waits for the person's yes.
    pub fn is_finished_work(&self) -> bool {
        match &self.from {
            NeedFrom::Run { .. } => {
                let first = self.offers.first().map(|offer| &offer.deed);
                matches!(first, Some(Deed::ReviewRun { .. }))
            }
            NeedFrom::PullRequest { ready, .. } => *ready,
            NeedFrom::Terminal { .. } | NeedFrom::AkashOs => false,
        }
    }
}

/// Where to look for the whole story.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum NeedFrom {
    Run {
        run: RunId,
    },
    Terminal {
        session: SessionId,
    },
    /// One whose [turn](crate::PullTurn) is the person's: something in it is broken or asked,
    /// or it only has to be merged.
    PullRequest {
        project: ProjectId,
        number: u64,
        /// Somebody else's words. It stands beside [`Need::asks`], and never in it.
        title: Foreign,
        /// It can go in as it is, and only the person's yes is missing.
        ready: bool,
    },
    AkashOs,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_urgent_comes_first_and_the_newest_of_two_that_are_equal() {
        let run = || NeedFrom::Run {
            run: RunId("run".into()),
        };
        let pull = |ready| NeedFrom::PullRequest {
            project: ProjectId("river".into()),
            number: 12,
            title: Foreign("Paint the pier".into()),
            ready,
        };
        let need = |id: &str, since_ms, from| Need {
            id: id.into(),
            asks: "It needs you.".into(),
            since_ms,
            by_ms: None,
            holds_up: vec![],
            from,
            offers: vec![],
        };
        let review = Offer {
            label: "Review it".into(),
            effect: "Shows every change.".into(),
            way_back: true,
            deed: Deed::ReviewRun {
                run: RunId("run".into()),
            },
        };
        let ends = |by_ms, need: Need| Need {
            by_ms: Some(by_ms),
            ..need
        };
        let holding = |agents: &[&str], need: Need| Need {
            holds_up: agents.iter().map(|&name| name.into()).collect(),
            ..need
        };
        let result = |id: &str, since_ms| Need {
            offers: vec![review.clone()],
            ..need(id, since_ms, run())
        };
        let order = [
            ends(100, need("due soon", 1, NeedFrom::AkashOs)),
            ends(200, holding(&["Kite"], need("due later", 9, run()))),
            holding(&["Kite", "Finch"], need("two wait", 1, run())),
            holding(&["Teal"], need("one waits", 2, run())),
            result("a result from just now", 8),
            need("ready to go in", 5, pull(true)),
            result("a result from this morning", 3),
            need("sign in again", 7, NeedFrom::AkashOs),
            need("checks failed", 4, pull(false)),
        ];
        let mut mixed: Vec<Need> = order.iter().rev().cloned().collect();
        mixed.sort_by_key(Need::urgency);
        let ids = |needs: &[Need]| needs.iter().map(|n| n.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&mixed), ids(&order));
    }
}
