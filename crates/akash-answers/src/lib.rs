//! Answers that AkashOS gives from its own records, without a model: where someone stopped,
//! what the agents did, what slows the computer down. And what an agent has answered, with
//! what it rests on.
//!
//! All of it is worked out from what the caller has read. Nothing in here touches a file, or
//! asks what time it is.

mod agents;
mod clock;
mod computer;
mod needs;
mod question;
mod reply;
mod stopped;
mod unseen;
mod words;

pub use agents::{Worked, agents};
pub use clock::{Clock, Day};
pub use computer::computer;
pub use needs::needs;
pub use question::{Question, Subject};
pub use reply::reply;
pub use stopped::{Looked, Project, Spot, Trace, What, pick, spot, stopped};
pub use unseen::{unseen, uses};

use akash_proto::{
    Evidence, Layout, MAX_NAME, MAX_VALUE, Provenance, Source, VIEW_VERSION, ViewSpec,
};

/// The sentence that answers a question, and what it rests on.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub says: String,
    /// What someone has to know about the sentence, such as what couldn't be read for it.
    pub note: Option<String>,
    pub evidence: Evidence,
    /// Questions that AkashOS can answer next.
    pub next: Vec<String>,
}

impl Answer {
    /// `from` ends "Read at 08:57 from …".
    fn new(says: impl Into<String>, from: impl Into<String>, clock: Clock) -> Self {
        let from = Source {
            says: from.into(),
            read_ms: clock.now_ms,
        };
        let from = vec![from];
        let evidence = Evidence {
            from,
            ..Evidence::default()
        };
        Self {
            says: says.into(),
            note: None,
            evidence,
            next: Vec::new(),
        }
    }

    /// Nothing was read for it, so it doesn't say when.
    fn unread(says: &str) -> Self {
        Self {
            says: says.into(),
            note: None,
            evidence: Evidence::default(),
            next: Vec::new(),
        }
    }

    fn then(mut self, next: &[&str]) -> Self {
        self.next = next.iter().map(|&next| next.into()).collect();
        self
    }

    /// As it goes to the window. No other view may have this `id`.
    pub fn view(self, id: String, request: String, clock: Clock) -> ViewSpec {
        let mut view = ViewSpec {
            version: VIEW_VERSION,
            id,
            request,
            title: self.says,
            summary: self.note,
            layout: Layout::Focus,
            cards: Vec::new(),
            evidence: Some(Box::new(self.evidence)),
            followups: self.next,
            words: None,
            provenance: Provenance::Local,
            created_ms: clock.now_ms,
        };
        akash_cards::set_quotations_apart(&mut view);
        view
    }
}

/// Text from outside, as long as one value may be. Empty when there is nothing to see.
fn cut(text: &str) -> String {
    akash_cards::in_one_line(text, MAX_VALUE - 1)
}

/// A name from outside, or what to call it when there is nothing to see.
fn name(text: &str, otherwise: &str) -> String {
    let name = akash_cards::in_one_line(text, MAX_NAME - 1);
    if name.is_empty() {
        return otherwise.into();
    }
    name
}
