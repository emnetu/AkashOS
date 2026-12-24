//! The geometry of the canvas: where things are, where you look, how you travel.
//!
//! Everything here is plain arithmetic. It knows nothing about a browser, a design or
//! what stands on the canvas, so the feel of the space can change without touching it.
//!
//! World units are what a placement is stored in. Screen units are CSS pixels.

mod camera;
mod flight;
mod ground;
mod shape;
mod steer;
mod table;

pub use camera::{Camera, Distance, Reach};
pub use flight::{Flight, settling};
pub use ground::{Wanted, clear_spot};
pub use shape::{Point, Rect, Size};
pub use steer::{Direction, toward};
pub use table::{Slot, Table, columns};
