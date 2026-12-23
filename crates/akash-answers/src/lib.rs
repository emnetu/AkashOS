//! Answers that AkashOS gives from its own records, without a model: where someone stopped,
//! what the agents did, where a name is used.
//!
//! All of it is worked out from what the caller has read. Nothing in here touches a file, or
//! asks what time it is.

mod clock;
mod question;
mod stopped;

pub use clock::Clock;
pub use question::{Question, read};
pub use stopped::{Day, Project, Spot, Trace, What, pick, spot, stopped};

use akash_proto::{Evidence, Layout, Provenance, VIEW_VERSION, ViewSpec};

/// The sentence that answers a question, and what it rests on.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub says: String,
    pub evidence: Evidence,
}

impl Answer {
    /// As it goes to the window. No other view may have this `id`.
    pub fn view(self, id: String, request: String, clock: Clock) -> ViewSpec {
        ViewSpec {
            version: VIEW_VERSION,
            id,
            request,
            title: self.says,
            summary: None,
            layout: Layout::Focus,
            cards: Vec::new(),
            evidence: Some(Box::new(self.evidence)),
            followups: Vec::new(),
            provenance: Provenance::Local,
            created_ms: clock.now_ms,
        }
    }
}
