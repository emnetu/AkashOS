//! What happened, or will, one below the other in time.

use leptos::prelude::*;

use super::{Head, Heading, breakable, plot::Drawing};
use crate::world::answers::{Drill, Way};

/// What state something is in. The marks are the same in every part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Done,
    Now,
    Next,
    Unknown,
    Failed,
    /// It waits for the person.
    You,
}

/// A state always has its words beside it, so the mark itself is silent.
#[component]
pub fn Mark(state: State) -> impl IntoView {
    let drawn = match state {
        State::Done => r#"<circle cx="6.5" cy="6.5" r="4.5" fill="var(--ink)"/>"#.to_owned(),
        State::Next => r#"<circle cx="6.5" cy="6.5" r="5.5" stroke="var(--edge)"/>"#.to_owned(),
        State::Unknown => {
            r#"<circle cx="6.5" cy="6.5" r="4.4" stroke="var(--ink)" stroke-width="2"/>"#.to_owned()
        }
        State::Failed => {
            r#"<path d="m3 3 7 7m0-7-7 7" stroke="var(--ink)" stroke-width="2.2"/>"#.to_owned()
        }
        State::You => r#"<svg x="-1" y="-2" width="16" height="16" viewBox="0 0 24 24" stroke="var(--needs)" stroke-width="2"><path d="M5 21V4"/><path fill="var(--needs)" d="M5 4c5.8-4 10 3.5 15.7-.2l-1.4 9.4C13.5 16.7 10 10.1 5 13.7Z"/></svg>"#
            .to_owned(),
        State::Now => {
            let mut drawing = Drawing::default();
            // Shares of its 13 pixels.
            drawing.guess(4, 34, |dice| {
                (0.5 + 0.185 * dice.normal(), 6.5 + 2.4 * dice.normal())
            });
            drawing.finish()
        }
    };
    view! { <svg class="sign" aria-hidden="true" inner_html=drawn></svg> }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Moment {
    pub id: String,
    /// When, or why nobody knows.
    pub when: Result<String, String>,
    pub state: State,
    pub name: String,
    pub way: Option<Way>,
    pub small: Option<String>,
    /// How long nothing happens after it, in words.
    pub silence: Option<String>,
}

#[component]
pub fn Moments(head: Head, moments: Vec<Moment>) -> impl IntoView {
    let moments = moments.into_iter().map(|moment| {
        let when = match moment.when {
            Ok(when) => view! { <time>{when}</time> }.into_any(),
            Err(why) => view! { <span class="why">{why}</span> }.into_any(),
        };
        let words = breakable(&moment.name);
        let name = match moment.way {
            Some(way) => view! { <Drill way>{words}</Drill> }.into_any(),
            None => words.into_any(),
        };
        let silent = moment.silence.is_some();
        view! {
            <li class:silent=silent data-testid="item" data-item-id=moment.id>
                {when}
                <Mark state=moment.state />
                <div>
                    <b>{name}</b>
                    {moment.small.map(|small| view! { <small>{small}</small> })}
                    {moment.silence.map(|words| view! { <span class="silence">{words}</span> })}
                </div>
            </li>
        }
    });
    view! {
        <section class="part moments">
            <Heading head />
            <ol>{moments.collect_view()}</ol>
        </section>
    }
}
