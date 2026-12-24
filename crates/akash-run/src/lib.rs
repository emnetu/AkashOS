//! Agents that work on a copy of a project, and what the person decides about it.
//!
//! An agent, whether a model or a script, can only use the tools in [`tools`]. They act
//! on a layer over the project and never on the project itself. A person reviews that
//! layer and applies it, and a way back is kept before the first file is written.
//!
//! The conversation with a model isn't here: whoever has the sign-in implements [`Agent`]
//! and gets nothing but a [`Brief`] and a [`Desk`]. See the README for what is guaranteed.

mod agent;
mod answers;
mod apply;
mod blocks;
mod called;
mod copy;
mod day;
mod desk;
mod found;
mod front;
mod given;
mod handover;
#[cfg(test)]
mod hostile;
mod ignored;
#[cfg(test)]
mod lab;
mod later;
mod may;
mod names;
mod news;
mod office;
mod outlook;
mod practice;
mod question;
mod reopening;
mod review;
mod rules;
mod runs;
mod standing;
mod store;
mod team;
mod tools;
mod unseen;
mod walk;
mod wall;

use akash_kernel::Kernel;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

pub use agent::{Agent, Agents, Answer, Before, Brief, INSTRUCTIONS, REMINDER};
pub use day::{Day, Moment};
pub use desk::Desk;
pub use front::{Drawn, Runs};
pub use office::Place;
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

impl Error {
    /// The same, said after the person wanted to start an agent.
    fn unstarted(self) -> Self {
        match self {
            Self::Conflict(why) => Self::Conflict(format!("{why} Nothing was started.")),
            error => error,
        }
    }
}

pub(crate) fn random_id(kernel: &dyn Kernel) -> Result<String> {
    let mut id = [0; 16];
    let filled = kernel.fill_random(&mut id);
    filled.map_err(|error| Error::Store(error.to_string()))?;
    Ok(URL_SAFE_NO_PAD.encode(id))
}
