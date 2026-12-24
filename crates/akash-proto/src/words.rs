//! What a model adds to a view that already stands.
//!
//! AkashOS finds what is shown and lays it out by itself, at once. A model never chooses
//! or moves anything. It can only say something about it, one checked sentence at a time,
//! in the room that the window has kept for it from the first frame.

use serde::{Deserialize, Serialize};

use crate::{ItemId, MAX_SENTENCE, ProviderId};

/// Somebody is about to say something about the view it comes with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coming {
    pub provider: ProviderId,
    /// Kept from the start and kept to the end, so that nothing moves when the words come,
    /// or when they don't.
    pub room: Room,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Room {
    /// A sentence or two, for what is answered by looking at it.
    Short,
    /// For a question that asks why, what to do, or for a text.
    Long,
}

impl Room {
    /// The most that is said in it, in characters. No more than this ever arrives.
    pub const fn letters(self) -> usize {
        match self {
            Self::Short => MAX_SENTENCE,
            Self::Long => 4 * MAX_SENTENCE,
        }
    }
}

/// One whole sentence. It was checked before it was sent, so it is never taken back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sentence {
    pub text: String,
    /// The things it is about. Each was found for this question, shown or not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub about: Vec<Named>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    pub id: ItemId,
    pub title: String,
    /// The item's last update when the sentence was checked, even if it wasn't on a card.
    #[serde(default)]
    pub updated_ms: i64,
}

/// Everything that was said about a view. The window puts it together, so that an answer
/// somebody keeps still has its words, and still says whose they are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Words {
    pub provider: ProviderId,
    /// Empty until the first sentence.
    pub model: String,
    pub room: Room,
    pub sentences: Vec<Sentence>,
    /// Why there are no more, if it wasn't finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
}

impl Words {
    pub fn new(coming: Coming) -> Self {
        Self {
            provider: coming.provider,
            model: String::new(),
            room: coming.room,
            sentences: Vec::new(),
            stopped: None,
        }
    }

    /// How much was said, in characters.
    pub fn letters(&self) -> usize {
        let texts = self.sentences.iter().map(|one| one.text.chars().count());
        texts.sum()
    }
}
