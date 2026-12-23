//! Everything a metric, chart or agenda card needs except its styling.
//!
//! The service writes its sentences from this crate and the surface draws its cards
//! from it, so the words and the picture always agree. Nothing here reads a clock.
//!
//! Start with the days a card covers. Everything about a metric is asked with them.
//!
//! ```
//! # use akash_figures::*;
//! # fn example(view: &akash_proto::ViewSpec, card: &akash_proto::Card, offset_min: i32) {
//! let now = Now { ms: view.created_ms, offset_min };
//! let window = Window::of(card, now);
//! # }
//! ```
//!
//! # Metric: `stat`, `strip`
//!
//! A strip is one of these for each item.
//!
//! ```
//! # use akash_figures::*;
//! # fn example(metric: &akash_proto::Metric, window: Window) -> Option<()> {
//! let reading = Reading::of(metric, window)?;
//! let headline = reading.text.to_string(); // "$149,040"
//! let change = match &reading.change {
//!     Ok(change) => change.to_string(), // "up 93%", and change.better is Some(true)
//!     Err(why) => why.to_string(),      // "Not enough history to compare"
//! };
//! // A line for a small space, with 3 pixels around it for the ends of the stroke.
//! let small = Line::of(metric, window, Frame::new(120.0, 32.0).inset(3.0, 3.0, 3.0, 3.0))?;
//! # Some(())
//! # }
//! ```
//!
//! # Metric: `goal`
//!
//! ```
//! # use akash_figures::*;
//! # fn example(reading: &Reading) -> Option<()> {
//! let goal = reading.goal.as_ref()?;
//! let track = goal.track(240.0); // fill up to track.value, mark track.target
//! let days = format!("{} of {} days", goal.days_met, goal.days);
//! # Some(())
//! # }
//! ```
//!
//! # Chart: `line`
//!
//! ```
//! # use akash_figures::*;
//! # fn example(metric: &akash_proto::Metric, window: Window, pointer_x: f64) -> Option<()> {
//! let frame = Frame::new(420.0, 200.0).inset(12.0, 12.0, 24.0, 44.0);
//! let line = Line::of(metric, window, frame)?;
//! let drawing = format!(r#"<path d="{}"/><path d="{}"/>"#, line.area, line.path);
//! let values = line.ticks(3); // "$0", "$5k" and "$10k", each with its height
//! let days = line.days(5); // Mondays, each with its position
//! let label = line.moment.map(|i| &line.spots[i]); // the day worth a note
//!
//! // A pointer and the arrow keys both choose a spot.
//! let mut chosen = line.nearest(pointer_x);
//! chosen = (chosen + 1).min(line.spots.len() - 1); // right
//! chosen = chosen.saturating_sub(1); // left
//! let spot = &line.spots[chosen]; // spot.x, spot.y, spot.at_ms, spot.text
//! # Some(())
//! # }
//! ```

mod across;
mod agenda;
mod bars;
mod compare;
mod curve;
mod frame;
mod line;
mod moment;
mod number;
mod reading;
mod scale;
mod series;
mod timetable;
mod window;

pub use across::TimeTick;
pub use agenda::{Agenda, Entry, Row, When};
pub use bars::{Bar, Bars};
pub use compare::{Compare, Stop};
pub use frame::Frame;
pub use line::{Line, Spot};
pub use moment::{Moment, MomentKind};
pub use number::{Part, Written};
pub use reading::{Change, Direction, Goal, Mark, NoChange, Reading, Track};
pub use scale::{Scale, Tick};
pub use timetable::{Block, Column, Free, HourTick, Timetable};
pub use window::{Now, Window};
