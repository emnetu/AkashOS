//! Where everything is, and how it stands.
//!
//! A place is a project the person works on. It says in one sentence how it stands and,
//! if it needs them, offers the answer beside it. A place with nothing to say is quiet.

use serde::{Deserialize, Serialize};

use crate::{Offer, ProjectId, RunId, SampleDay, SessionId};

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
    /// "Copilot needs you to sign in again."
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

/// Where to look for the whole story.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum NeedFrom {
    Run { run: RunId },
    Terminal { session: SessionId },
    AkashOs,
}
