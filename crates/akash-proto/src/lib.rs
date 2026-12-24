//! The typed contract shared by the AkashOS services, the agent and the surface.
//!
//! Three shapes matter most:
//! - [`Item`]: one thing in the agent-first filesystem.
//! - [`ViewPlan`]: what an agent is allowed to say. It names cards and item ids.
//!   It cannot carry markup, code, links or data values.
//! - [`ViewSpec`]: what the surface draws, after the plan was validated and every
//!   id was replaced with the real item it names.
//!
//! What a model says about a view comes after it, as [`Words`].

mod answer;
mod api;
mod checkpoint;
mod code;
mod deed;
mod history;
mod item;
mod live;
mod machine;
mod memory;
mod place;
mod pull_request;
mod run;
mod run_answer_undo;
mod sample;
mod screen;
mod setting;
mod stream;
mod team;
mod view;
mod web;
mod words;

pub use answer::*;
pub use api::*;
pub use checkpoint::*;
pub use code::*;
pub use deed::*;
pub use history::*;
pub use item::*;
pub use live::*;
pub use machine::*;
pub use memory::*;
pub use place::*;
pub use pull_request::*;
pub use run::*;
pub use run_answer_undo::*;
pub use sample::*;
pub use screen::*;
pub use setting::*;
pub use stream::*;
pub use team::*;
pub use view::*;
pub use web::*;
pub use words::*;
