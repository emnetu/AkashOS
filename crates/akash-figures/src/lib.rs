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
//! let days = match &reading.over {
//!     Some(over) => format!("the {over} on record"), // some days are missing
//!     None => format!("the last {} days", window.days),
//! };
//! let change = match &reading.change {
//!     // The total has today in it. The change leaves today out until it is over.
//!     Ok(change) => match &change.over {
//!         Some(over) => format!("{change} over {over}"), // "up 93% over 29 days"
//!         None => change.to_string(), // "up 93%", and change.better is Some(true)
//!     },
//!     Err(why) => why.to_string(), // "Not enough history to compare"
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
//!
//! # Chart: `bars`
//!
//! ```
//! # use akash_figures::*;
//! # fn example(metric: &akash_proto::Metric, window: Window, frame: Frame, pointer_x: f64) -> Option<()> {
//! let bars = Bars::of(metric, window, frame, 3.0)?; // 3 pixels between two bars
//! let each = Written::length(bars.each_ms); // "1 day", or "7 days" in a narrow card
//! for bar in &bars.bars {
//!     let shape = bar.path(2.0); // a path with corners of 2 pixels
//!     let pale = bar.unfinished || bar.partial; // a day that is not over, or half a week
//! }
//! let highlighted = bars.best.map(|i| &bars.bars[i]);
//! let chosen = &bars.bars[bars.nearest(pointer_x)]; // chosen.text, from_ms and to_ms
//! # Some(())
//! # }
//! ```
//!
//! # Chart: `compare`
//!
//! ```
//! # use akash_figures::*;
//! # fn example(metrics: &[&akash_proto::Metric], window: Window, pointer_x: f64) -> Option<()> {
//! // Each metric gets a `Line` in this frame. Give each an `<svg>` of its own.
//! let frame = Frame::new(420.0, 72.0).inset(8.0, 12.0, 4.0, 44.0);
//! let compare = Compare::of(metrics, window, frame)?;
//! let stop = &compare.stops[compare.nearest(pointer_x)]; // one day, in all of them
//! for (line, spot) in compare.lines.iter().zip(&stop.spots) {
//!     let Some(line) = line else { continue }; // nothing was recorded
//!     let chosen = spot.map(|i| &line.spots[i]);
//! }
//! let days = compare.days(5); // under the last chart only
//! # Some(())
//! # }
//! ```
//!
//! # Agenda: `timeline`
//!
//! For an agenda `now` has to tick.
//!
//! ```
//! # use akash_figures::*;
//! # fn example(events: &[&akash_proto::Event], now: Now) {
//! let agenda = Agenda::of(events, now);
//! for row in &agenda.rows {
//!     match row {
//!         Row::Day { at_ms, from_today } => {} // a heading, such as "Tomorrow"
//!         Row::Event(entry) => {
//!             let event = events[entry.event];
//!             let faded = entry.when == When::Past;
//!             let same_time = entry.clashes_with.map(|i| events[i]);
//!         }
//!         Row::Free { from_ms, to_ms } => {
//!             let free = Written::length(to_ms - from_ms); // "4 h"
//!         }
//!         Row::Now => {} // a line across
//!     }
//! }
//! let next = agenda.next.map(|i| events[i]);
//! # }
//! ```
//!
//! # Agenda: `week`
//!
//! ```
//! # use akash_figures::*;
//! # fn example(events: &[&akash_proto::Event], now: Now) {
//! // The days with something on them. `0..7` gives the seven from today.
//! let days = Agenda::of(events, now).days;
//! let frame = Frame::new(560.0, 320.0).inset(8.0, 0.0, 8.0, 36.0);
//! let week = Timetable::of(events, now, days, frame, 22.0); // no block under 22 pixels
//! for column in &week.columns {
//!     for block in &column.blocks {
//!         let event = events[block.event]; // at block.x, y, width and height
//!     }
//!     let line = column.now; // today has one
//! }
//! let hours = week.hours(6); // 10, 12, 14 and 16, each with its height
//! # }
//! ```
//!
//! # Agenda: `event`
//!
//! ```
//! # use akash_figures::*;
//! # fn example(event: &akash_proto::Event, now: Now) {
//! let entry = Entry::of(event, now); // entry.when, and entry.passed for a progress bar
//! let length = if entry.all_day {
//!     format!("{} days", entry.days)
//! } else {
//!     Written::length(event.end_ms - event.start_ms).to_string() // "1 h 30 min"
//! };
//! # }
//! ```
//!
//! # A question about a metric
//!
//! ```
//! # use akash_figures::*;
//! # fn example(metric: &akash_proto::Metric, window: Window, now: Now) -> Option<()> {
//! // "How many in total?"
//! let total = Reading::of(metric, Window::all(metric, now))?.text;
//! // "How many nights did I sleep more than 7 hours?"
//! let nights = Tally::above(metric, window, 7.0)?;
//! let answer = format!("{} of {} were above {}", nights.days, nights.out_of, nights.line);
//! # Some(())
//! # }
//! ```

mod across;
mod agenda;
mod bars;
mod calendar;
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
pub use reading::{Change, Direction, Goal, Mark, NoChange, Reading, Tally, Track};
pub use scale::{Scale, Tick};
pub use timetable::{Block, Column, Free, HourTick, Timetable};
pub use window::{Now, Window};
