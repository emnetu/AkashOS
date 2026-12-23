//! What an answer is drawn with. A part is named by what it shows, takes plain values, and
//! doesn't know where they come from. Their look and their class names are Look N's, so
//! `style/world/answer-parts.css` fits them as it is.
//!
//! | Part | The question | Falls back to |
//! | --- | --- | --- |
//! | `number` | How much? | its sentence |
//! | `change` | Since when? | one number, or a table |
//! | `compare` | Which is most? | a table |
//! | `moments` | What happened when? | a table |
//! | `table` | Which ones? | one line for each |
//!
//! One grain is one record. A solid stroke or bar is worked out from records, loose grains
//! are an estimate, and a gap says why nothing is known. A place along a picture is a share
//! of its width and a height is in pixels, so a part fits any width and its height is known
//! before the first value arrives.

mod change;
mod compare;
mod moments;
mod number;
mod plot;
mod table;

use leptos::{either::EitherOf3, prelude::*};

pub use change::{Few, Many, Point, Stroke};
pub use compare::{Bar, Compare};
pub use moments::{Mark, Moment, Moments, State};
pub use number::{Aim, Fact, Facts, Figure, Number};
pub use plot::{Grain, Words};
pub use table::{Cell, Column, Row, Table};
pub use text::Text;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Check,
    File,
    Flag,
    Mail,
    Pin,
    Play,
    Right,
    Search,
}

/// One of B's signs. They have no words, so they never stand alone.
#[component]
pub fn Sign(icon: Icon) -> impl IntoView {
    let drawn = match icon {
        Icon::Check => r#"<path d="m4 12 5 5 11-11" stroke-width="2"/>"#,
        Icon::File => {
            r#"<path d="M5 4q0-1.5 1.5-1.5H14l5 5v12q0 2-2 2H7q-2 0-2-2Zm9-1v5h5M9 12h6m-6 4h4"/>"#
        }
        Icon::Flag => {
            r#"<path d="M5 21V4"/><path fill="currentColor" d="M5 4c5.8-4 10 3.5 15.7-.2l-1.4 9.4C13.5 16.7 10 10.1 5 13.7Z"/>"#
        }
        Icon::Mail => {
            r#"<rect x="2" y="4.5" width="20" height="15" rx="3.5"/><path d="m3 6 8 6.3q1 .8 2 0L21 6"/>"#
        }
        Icon::Pin => {
            r#"<path d="m8 8 6.5-4.5L14 2l8 8-1.5-.5L16 16l.4 3L5 7.6ZM10.5 13.5 3 21"/>"#
        }
        Icon::Play => {
            r#"<path fill="currentColor" d="M6.5 4.6q0-1.9 1.7-.9L20 11q1.4 1 0 2L8.2 20.3q-1.7 1-1.7-.9Z"/>"#
        }
        Icon::Right => r#"<path d="m9 5 7 7-7 7"/>"#,
        Icon::Search => r#"<circle cx="10" cy="10" r="7.25"/><path d="m15.5 15.5 6 6"/>"#,
    };
    view! { <svg viewBox="0 0 24 24" aria-hidden="true" inner_html=drawn></svg> }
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
        for (number, text) in [(7, "7"), (300, "300"), (1200, "1,200"), (149_040, "149,040")] {
            assert_eq!(super::thousands(number), text);
        }
    }
}