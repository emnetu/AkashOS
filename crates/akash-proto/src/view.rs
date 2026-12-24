use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Evidence, Item, ItemId, ProviderId, Words};

pub const VIEW_VERSION: u16 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    /// A short written answer. Holds no items.
    Answer,
    Email,
    Metric,
    Chart,
    Media,
    Todo,
    Note,
    File,
    Agenda,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// One thing, given the whole stage.
    Focus,
    /// A lead card with a supporting column.
    Split,
    /// Several cards of mixed weight.
    Board,
    /// Image-led.
    Gallery,
    /// A single reading column.
    Column,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Emphasis {
    Hero,
    #[default]
    Regular,
    Quiet,
}

/// What an agent is allowed to say. Unknown fields are rejected.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewPlan {
    /// A few words naming what the person is looking at.
    pub title: String,
    /// The concise answer, in one or two plain sentences.
    #[serde(default)]
    pub summary: Option<String>,
    pub layout: Layout,
    pub cards: Vec<CardPlan>,
    /// Up to three natural next requests.
    #[serde(default)]
    pub followups: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CardPlan {
    pub kind: CardKind,
    /// One of the variants the card library declares for this kind.
    #[serde(default)]
    pub variant: Option<String>,
    #[serde(default)]
    pub emphasis: Emphasis,
    #[serde(default)]
    pub title: Option<String>,
    /// One line of framing. For an answer card, the answer itself.
    #[serde(default)]
    pub note: Option<String>,
    /// Ids of real items. Values are always read from the filesystem.
    #[serde(default)]
    pub items: Vec<ItemId>,
    /// How many days of history a metric or chart covers.
    #[serde(default)]
    pub window_days: Option<u16>,
    /// How many days ago that window ended. Left out, it ends today. With a window
    /// of 1, a value of 1 is yesterday. With 7 and 7, it is the week before this one.
    #[serde(default)]
    pub window_ended_days_ago: Option<u16>,
    /// How many days earlier the days are that a change is measured against. Left out, they are
    /// the ones just before the window. For 1 to 23 December, 30 makes that 1 to 23 November.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_against: Option<u16>,
    #[serde(default)]
    pub drill: Option<DrillTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "to", rename_all = "snake_case", deny_unknown_fields)]
pub enum DrillTarget {
    /// One item, in full.
    Item { id: ItemId },
    /// Everything connected to an item.
    Related { id: ItemId },
    /// A fuller view, described as a request.
    Ask { request: String },
}

/// What the surface draws: a validated plan with every id replaced by its item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewSpec {
    pub version: u16,
    pub id: String,
    pub request: String,
    pub title: String,
    #[serde(default)]
    pub summary: Option<String>,
    pub layout: Layout,
    pub cards: Vec<Card>,
    /// What the title rests on. An answer has either this or cards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<Box<Evidence>>,
    #[serde(default)]
    pub followups: Vec<String>,
    /// What a model said about it. The service sends it afterwards, sentence by sentence,
    /// and the window puts it here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<Box<Words>>,
    /// Set by the service. An agent cannot claim it.
    pub provenance: Provenance,
    pub created_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub id: String,
    pub kind: CardKind,
    pub variant: String,
    #[serde(default)]
    pub emphasis: Emphasis,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub items: Vec<Item>,
    #[serde(default)]
    pub window_days: Option<u16>,
    #[serde(default)]
    pub window_ended_days_ago: Option<u16>,
    /// How many days earlier the days are that a change is measured against. Left out, they are
    /// the ones just before the window. For 1 to 23 December, 30 makes that 1 to 23 November.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_against: Option<u16>,
    #[serde(default)]
    pub drill: Option<DrillTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Provenance {
    /// Composed on this machine by rules, with no model involved.
    Local,
    Model {
        provider: ProviderId,
        model: String,
    },
}
