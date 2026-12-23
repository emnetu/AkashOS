//! The typed contract shared by the AkashOS services, the agent and the surface.
//!
//! Three shapes matter most:
//! - [`Item`]: one thing in the agent-first filesystem.
//! - [`ViewPlan`]: what an agent is allowed to say. It names cards and item ids.
//!   It cannot carry markup, code, links or data values.
//! - [`ViewSpec`]: what the surface draws, after the plan was validated and every
//!   id was replaced with the real item it names.

mod api;
mod item;
mod live;
mod screen;
mod stream;
mod view;
mod web;

pub use api::*;
pub use item::*;
pub use live::*;
pub use screen::*;
pub use stream::*;
pub use view::*;
pub use web::*;
