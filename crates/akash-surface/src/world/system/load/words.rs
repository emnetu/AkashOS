//! What is written about the computer's load.

use akash_proto::{MachineOwner, Setting};
use leptos::prelude::window;

use super::{Cause, Load, News, cause, is_waiting, lead};
use crate::{canvas::cards::format::Clock, world::keys};

pub const TITLE: &str = "What's using your computer";
pub const SEE: &str = "See what's running";
pub const NOT_MEASURED: &str = "It wasn't measured.";
/// A share or a memory that wasn't measured. Never a zero.
const MISSING: &str = "–";

pub fn share(share: Option<f32>) -> String {
    match share {
        None => MISSING.into(),
        Some(share) if share > 0.0 && share < 1.0 => "<1%".into(),
        Some(share) => format!("{share:.0}%"),
    }
}

pub fn size(bytes: Option<u64>) -> String {
    match bytes {
        None => MISSING.into(),
        Some(bytes) if bytes < 999_500_000 => format!("{:.0} MB", bytes as f64 / 1e6),
        Some(bytes) => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

/// How a terminal is called: the first in its project, or the `nth`.
pub fn terminal(project: Option<&str>, nth: usize) -> String {
    let Some(project) = project else {
        return "A terminal".into();
    };
    let nth = match nth {
        0 | 1 => return format!("The terminal in {project}"),
        2 => "second".into(),
        3 => "third".into(),
        4 => "fourth".into(),
        5 => "fifth".into(),
        _ => {
            let end = match (nth / 10 % 10, nth % 10) {
                (1, _) => "th",
                (_, 1) => "st",
                (_, 2) => "nd",
                (_, 3) => "rd",
                _ => "th",
            };
            format!("{nth}{end}")
        }
    };
    format!("The {nth} terminal in {project}")
}

/// Whoever isn't a terminal, as a sentence calls them.
pub fn other(owner: &MachineOwner) -> String {
    match owner {
        MachineOwner::AkashOs => "AkashOS itself".into(),
        MachineOwner::Provider { provider } => Setting::Provider(Some(*provider)).value(),
        MachineOwner::Terminal { .. } => "A terminal".into(),
        MachineOwner::DevServer { .. } => "A server".into(),
        MachineOwner::Agent { .. } => "An agent".into(),
    }
}

/// The same name in the list, where it says what someone is there for.
pub fn listed(owner: &MachineOwner, who: String) -> String {
    match owner {
        MachineOwner::Provider { .. } => format!("{who}, for what you ask"),
        _ => who,
    }
}

/// The same name inside a sentence: "Ctrl C went to the terminal in harbour."
pub fn inside(who: &str) -> String {
    let small = |it: &str| who.strip_prefix(it).map(|rest| (it.to_lowercase(), rest));
    let begun = ["The ", "A ", "An "].into_iter().find_map(small);
    begun.map_or_else(|| who.into(), |(it, rest)| format!("{it}{rest}"))
}

/// What someone did to a terminal, on its line.
pub fn news(news: News, clock: &Clock) -> String {
    match news {
        News::Closed { at_ms } => format!("You closed it at {}.", clock.exact(at_ms)),
        News::Asked { at_ms, .. } => {
            let still = match news.is_ignored() {
                true => ", but it's still busy",
                false => "",
            };
            format!("Ctrl C went to it at {}{still}.", clock.exact(at_ms))
        }
    }
}

/// Why it's slow, for someone who is at a project with `own` terminals. Nothing where
/// something is at work, but nobody has to wait for it.
pub fn why(
    loads: &[Load],
    who: impl Fn(&MachineOwner) -> String,
    own: impl Fn(&MachineOwner) -> bool,
) -> Option<String> {
    let Some(Cause::One(owner)) = cause(loads) else {
        return lead(loads);
    };
    let so = match is_waiting(loads, &owner, own) {
        true => ", so yours is slower",
        false => "",
    };
    Some(format!("{} takes most of the processor{so}.", who(&owner)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Computer {
    Windows,
    Mac,
    Other,
}

impl Computer {
    /// The one that somebody sits at.
    pub fn here() -> Self {
        let platform = window().navigator().platform().unwrap_or_default();
        match keys::is_mac() {
            true => Self::Mac,
            false if platform.starts_with("Win") => Self::Windows,
            false => Self::Other,
        }
    }

    /// Where to see everything that AkashOS doesn't.
    pub fn outside(self) -> &'static str {
        match self {
            Self::Windows => {
                "AkashOS only sees what runs in it. For the rest of your computer: Task Manager, \
                 Ctrl Shift Esc."
            }
            Self::Mac => {
                "AkashOS only sees what runs in it. For the rest of your Mac: Activity Monitor."
            }
            Self::Other => {
                "AkashOS only sees what runs in it. For the rest of your computer: its own system \
                 monitor."
            }
        }
    }

    /// Instead of the list, where nothing can be measured.
    pub fn blind(self) -> &'static str {
        match self {
            Self::Windows => {
                "Without Docker, AkashOS can't measure what uses your computer. Task Manager can: \
                 Ctrl Shift Esc."
            }
            Self::Mac => {
                "Without Docker, AkashOS can't measure what uses your Mac. Activity Monitor can."
            }
            Self::Other => {
                "AkashOS can't measure what uses your computer. Its own system monitor can."
            }
        }
    }
}
