//! What an area finds for the words: files and lines, say. There can be hundreds of them,
//! and the list shows five at a time.

use std::sync::Arc;

use leptos::prelude::*;

/// How many rows are in sight.
pub const PAGE: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// What the field does with these words, for whoever can't see the list: "Find a file".
    pub asks: Option<&'static str>,
    /// Only an explicit project search can offer a way to look elsewhere.
    pub search: Option<Search>,
    /// "Matches in Crossing"
    pub name: String,
    /// "3 file names · 12 matching lines", or why there is nothing.
    pub line: String,
    pub rows: Arc<[Row]>,
    /// More is on its way. `Enter` waits for the first row.
    pub looking: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Search {
    pub query: String,
    pub missed: bool,
    /// The inspected path and line may be on another page now.
    pub marked: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The folder. It is the first to be cut short.
    pub folder: String,
    /// "board.rs:8:21"
    pub title: String,
    /// "300 lines", or a line of text with the match marked.
    pub about: Vec<(String, bool)>,
}

impl Found {
    /// The rows in sight around a chosen one.
    pub fn page(&self, chosen: usize) -> std::ops::Range<usize> {
        let start = chosen.min(self.rows.len().saturating_sub(1)) / PAGE * PAGE;
        start..self.rows.len().min(start + PAGE)
    }
}

/// How many there are, and which of them are in sight.
#[component]
pub fn Line(
    found: Memo<Option<Found>>,
    elsewhere: Signal<Option<String>>,
    /// The chosen row, counted from the first.
    chosen: Signal<usize>,
    #[prop(into)] turn: Callback<isize>,
) -> impl IntoView {
    let world = super::World::expect();
    let page = move || {
        found.with(|found| {
            let found = found.as_ref().filter(|found| found.rows.len() > PAGE)?;
            Some((found.page(chosen.get()), found.rows.len()))
        })
    };
    let name = move || found.with(|found| found.as_ref().map(|found| found.name.clone()));
    let line = move || found.with(|found| found.as_ref().map(|found| found.line.clone()));
    view! {
        <div
            class="w-found"
            role="group"
            aria-label=name
            hidden=move || line().is_none_or(|line| line.is_empty())
        >
            <span role="status">{line}</span>
            {move || elsewhere.get().map(|query| view! {
                <button
                    class="link"
                    on:mousedown=|event| event.prevent_default()
                    on:click=move |_| world.asking.begin_with(world, &query)
                >
                    "Look in your mail, notes and plans"
                </button>
            })}
            {move || {
                page()
                    .map(|(page, count)| {
                        view! {
                            <span>
                                {format!("{}-{} of {}", page.start + 1, page.end, grouped(count))}
                            </span>
                            <button
                                tabindex="-1"
                                disabled=page.start == 0
                                on:mousedown=|event| event.prevent_default()
                                on:click=move |_| turn.run(-(PAGE as isize))
                            >
                                "Previous"
                                <kbd>"PgUp"</kbd>
                            </button>
                            <button
                                tabindex="-1"
                                disabled=page.end == count
                                on:mousedown=|event| event.prevent_default()
                                on:click=move |_| turn.run(PAGE as isize)
                            >
                                "Next"
                                <kbd>"PgDn"</kbd>
                            </button>
                        }
                    })
            }}
        </div>
    }
}

/// 20000 as "20,000".
pub fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let first = digits.len() % 3;
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && at % 3 == first {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_always_full_steps_from_the_first() {
        let row = Row {
            folder: String::new(),
            title: "board.rs".into(),
            about: Vec::new(),
        };
        let found = |count| Found {
            asks: None,
            search: None,
            name: String::new(),
            line: String::new(),
            rows: vec![row.clone(); count].into(),
            looking: false,
        };
        assert_eq!(found(0).page(0), 0..0);
        assert_eq!(found(12).page(4), 0..5);
        assert_eq!(found(12).page(5), 5..10);
        assert_eq!(found(12).page(99), 10..12);
        assert_eq!(found(10).page(9), 5..10);
    }

    #[test]
    fn large_counts_are_easy_to_read() {
        for (number, text) in [
            (7, "7"),
            (100, "100"),
            (1000, "1,000"),
            (1234567, "1,234,567"),
        ] {
            assert_eq!(grouped(number), text);
        }
    }
}
