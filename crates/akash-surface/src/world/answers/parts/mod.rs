//! What an answer is drawn with. A part is named by what it shows, takes plain values, and
//! doesn't know where they come from. Their look and their class names are Look N's, so
//! `style/world/answer-parts.css` fits them as it is.
//!
//! | Part | The question | Falls back to |
//! | --- | --- | --- |
//! | `number` | How much? | its sentence |
//! | `change` | Since when? | one number, or a table |
//! | `several` | How do these go together? | a table |
//! | `compare` | Which is most? | a table |
//! | `moments` | What happened when? | a table |
//! | `schedule` | What is on, and what is between? | a table |
//! | `pictures` | What does it look like? | their names |
//! | `table` | Which ones? | one line for each |
//!
//! One grain is one record. A solid stroke or bar is worked out from records, loose grains
//! are an estimate, and a gap says why nothing is known. A place along a picture is a share
//! of its width and a height is in pixels, so a part fits any width and its height is known
//! before the first value arrives.

mod cell;
mod change;
mod compare;
mod large;
mod moments;
mod number;
mod pictures;
mod plot;
mod schedule;
mod several;
mod sheet;
mod stops;
mod table;
mod text;
mod tick;

use leptos::{either::EitherOf3, prelude::*};

pub use cell::{Cell, Column, Row, Voice};
pub use change::{Change, Day, Form, Mark, Named, Picture, Told, WIDE, beside};
pub use large::Large;
pub use number::{Figure, Number};
pub use pictures::{Album, Pictures, Room, Shot};
pub use schedule::{Date, Plan, Schedule, Stretch};
pub use several::{Series, Several, Shared};
pub use stops::enter;
pub use table::Table;
pub use text::Text;
pub use tick::Tick;

pub use crate::world::icon::{Icon, Sign};

/// The sentence of a part, and a line about it. A part that is the whole answer has none:
/// its sentence is the headline then, and nothing is said twice.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Head {
    pub says: Option<String>,
    pub about: Option<String>,
}

/// While somebody reads a picture, the words of a grain take the place of the line about it.
#[component]
pub fn Heading(
    head: Head,
    #[prop(optional_no_strip)] read: Option<Signal<Option<String>>>,
    /// A press on what is read opens it.
    #[prop(optional)]
    opens: bool,
) -> impl IntoView {
    let Head { says, about } = head;
    let about = (about.is_some() || read.is_some()).then(|| {
        // The line is there before anything is read, so that nothing moves.
        let about = about.unwrap_or_else(|| "\u{a0}".into());
        view! {
            <p class="about">
                <span>{about}</span>
                {read
                    .map(|read| {
                        view! {
                            <output>
                                <span>{move || read.get()}</span>
                                {opens.then(|| view! { <Sign icon=Icon::Right /> })}
                            </output>
                        }
                    })}
            </p>
        }
    });
    (says.is_some() || about.is_some()).then(|| {
        view! {
            <header>{says.map(|says| view! { <h3 class="says">{says}</h3> })} {about}</header>
        }
    })
}

/// "14,020".
pub fn thousands(number: usize) -> String {
    let digits = number.to_string();
    let first = digits.len() % 3;
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && at % 3 == first {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Text that may break after the signs that hold paths and names together, so a long one
/// never pushes a column wide.
pub fn breakable(text: &str) -> impl IntoView + use<> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['/', '_', '-', ':', '\\']) {
        let (piece, after) = rest.split_at(at + 1);
        pieces.push(piece.to_owned());
        rest = after;
    }
    let last = rest.to_owned();
    match pieces.len() {
        0 => EitherOf3::A(last),
        // A sentence with a hyphen in it breaks at its spaces.
        _ if text.contains(' ') => EitherOf3::B(text.to_owned()),
        _ => EitherOf3::C(view! {
            {pieces.into_iter().map(|piece| view! { {piece} <wbr /> }).collect_view()} {last}
        }),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn long_numbers_are_set_in_threes() {
        for (number, text) in [
            (7, "7"),
            (300, "300"),
            (1200, "1,200"),
            (149_040, "149,040"),
        ] {
            assert_eq!(super::thousands(number), text);
        }
    }
}
