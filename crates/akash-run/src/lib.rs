//! Agents that work on a copy of a project, and what the person decides about it.
//!
//! An agent, whether a model or a script, can only use the tools in [`tools`]. They act
//! on a layer over the project and never on the project itself. A person reviews that
//! layer and applies it, and a way back is kept before the first file is written.
//!
//! The conversation with a model isn't here: whoever has the sign-in implements [`Agent`]
//! and gets nothing but a [`Brief`] and a [`Desk`]. See the README for what is guaranteed.

// Until the runs themselves use it, in the next commits.
#![allow(dead_code)]

mod copy;
mod names;
mod store;
mod tools;
mod walk;

pub use tools::{Tool, tools};

/// What went wrong, as a sentence for the person.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Missing(&'static str),
    /// It can't be done as things are now.
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Invalid(&'static str),
    #[error("{0}")]
    Full(&'static str),
    /// For the log. The person only hears that storage failed.
    #[error("the runs could not be stored: {0}")]
    Store(String),
}

pub type Result<T> = std::result::Result<T, Error>;
