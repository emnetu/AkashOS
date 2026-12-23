//! What the words in the asking field mean, when they mean something to do.
//!
//! The service understands them and answers with an [`Offer`], the same kind of thing a
//! button carries. Nothing here guesses: words the service didn't understand are a
//! question.

use akash_proto::{Glance, Offer};

/// What Enter would do, besides asking. The service doesn't say so yet.
pub fn understood(_glance: &Glance) -> Option<Offer> {
    None
}
