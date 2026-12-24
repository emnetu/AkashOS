//! The files of a pull request, where nothing shows better what it changes. Each of them leads
//! to its lines.

use leptos::prelude::*;

use super::{Changes, Files, change::fact, seen, words};
use crate::world::work::{head::parts, state::Work};

/// So many of them show. All of them are one step closer.
const MOST: usize = 9;

#[component]
pub fn Paths(work: Work) -> impl IntoView {
    let of = fact(work, |row| seen(&row.pull));
    let changes = Memo::new(move |_| of.with(|of| of.as_ref().map(|of| work.changes(of))));
    let rows = move || {
        let changes = changes.get()?;
        let Files::Here(read) = changes.files.get() else {
            return None;
        };
        let row = |at: usize| {
            let file = &read.files[at];
            let open = move |_| {
                let number = of.with_untracked(|of| of.as_ref().map(|of| of.number));
                changes.at.set(at);
                changes.depth.set_value(None);
                number
                    .into_iter()
                    .for_each(|number| work.open_lines(number));
            };
            view! {
                <li>
                    <button class="link" aria-label=file.path.clone() on:click=open>
                        {parts(&file.path)}
                    </button>
                    <small>{words::signs(file)}</small>
                </li>
            }
        };
        let shown = read.files.len().min(MOST);
        Some((0..shown).map(row).collect_view())
    };
    let has_any = Memo::new(move |_| {
        let is_here =
            |changes: Changes| changes.files.with(|files| matches!(files, Files::Here(_)));
        changes.get().is_some_and(is_here)
    });
    view! {
        <Show when=move || has_any.get()>
            <ul class="w-work-paths" aria-label="Its files">{rows}</ul>
        </Show>
    }
}
