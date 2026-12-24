//! An invented day of someone who directs many agents, played in place of real runs. It is only
//! there when the service was started for it.

#![allow(dead_code)]

mod after;
mod clock;
mod doors;
mod events;
mod hands;
mod pictures;
mod player;
mod pulls;
mod scene;
mod stands;
mod story;
mod told;
mod when;

#[cfg(test)]
mod tests;

pub use player::Day;
pub use when::Moment;
