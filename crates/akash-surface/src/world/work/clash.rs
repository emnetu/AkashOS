//! Two versions of the same lines, one beside the other. Saving waits until someone chooses.
//!
//! They stand below the text, so that nothing moves under the hands of whoever still types.

use std::ops::Range;

use leptos::prelude::*;

use super::{
    draft::spoken,
    head::stay,
    merge::Clash,
    state::{File, Work},
    text::alike,
};
use crate::canvas::cards::format::capital;

/// More lines than this wouldn't help anybody to choose.
const SHOWN: usize = 40;

#[component]
pub fn Choice(work: Work, file: File) -> impl IntoView {
    let clashes = file.draft.clashes;
    let clash = Memo::new(move |_| clashes.with(|clashes| clashes.first().cloned()));
    move || {
        clash
            .get()
            .map(|clash| view! { <Versions work file clash /> })
    }
}

#[component]
fn Versions(work: Work, file: File, clash: Clash) -> impl IntoView {
    let more = move || {
        let left = file.draft.clashes.with(Vec::len).saturating_sub(1);
        (left > 0).then(|| format!("{left} more after this"))
    };
    let said = said(&clash);
    let use_saved = match clash.theirs.is_empty() {
        true => format!("Remove {} here too", spoken(&clash.mine)),
        false => format!("Use saved {} only", spoken(&clash.theirs)),
    };
    // They change with every letter that is typed into them.
    let ranges = (clash.theirs.clone(), clash.mine.clone());
    let both = Memo::new(move |_| {
        file.draft.edits.track();
        file.turn.track();
        file.versions(&ranges.0, &ranges.1, SHOWN)
    });
    let saved = move || both.with(|(saved, mine)| pieces(saved, mine));
    let mine = move || both.with(|(saved, mine)| pieces(mine, saved));
    let clash = StoredValue::new(clash);
    let choose = move |choice: fn(&File, &Clash)| {
        clash.with_value(|clash| choice(&file, clash));
        work.go_on(file);
    };
    view! {
        <section class="w-work-choice" aria-label=said.clone()>
            <p class="line">
                {said}
                <small class="tail">{more}</small>
            </p>
            <div class="w-work-versions">
                <Version name="Saved" range=clash.with_value(|clash| clash.theirs.clone()) lines=saved />
                <Version name="Draft" range=clash.with_value(|clash| clash.mine.clone()) lines=mine />
            </div>
            <p class="line">
                <button
                    class="secondary"
                    data-field=file.choice()
                    on:mousedown=stay
                    on:click=move |_| choose(File::use_saved)
                >
                    {use_saved}
                </button>
                <button
                    class="secondary"
                    on:mousedown=stay
                    on:click=move |_| choose(File::keep_mine)
                >
                    "Keep my draft instead"
                </button>
                <button
                    class="link"
                    on:mousedown=stay
                    on:click=move |_| choose(|file, _| file.use_all_saved())
                >
                    "Use entire saved file"
                </button>
            </p>
        </section>
    }
}

/// A line as the text before a difference, the difference and the text behind it.
type Pieces = [String; 3];

#[component]
fn Version(
    name: &'static str,
    range: Range<usize>,
    lines: impl Fn() -> Vec<Pieces> + Send + 'static,
) -> impl IntoView {
    let digits = range.end.to_string().len();
    let left = range.len().saturating_sub(SHOWN);
    view! {
        <div>
            <h4>{name}</h4>
            {range.is_empty().then(|| view! { <p>"Not there any more"</p> })}
            <div
                class="source w-work-version"
                style=format!("--from: {}; --digits: {digits}", range.start)
            >
                {move || {
                    let line = |[before, piece, after]: Pieces| view! {
                        <div class="w-work-line">
                            {before}
                            {(!piece.is_empty()).then(|| view! { <mark>{piece}</mark> })}
                            {after}
                        </div>
                    };
                    lines().into_iter().map(line).collect_view()
                }}
            </div>
            {(left > 0).then(|| view! { <small>{format!("and {left} more lines")}</small> })}
        </div>
    }
}

fn said(clash: &Clash) -> String {
    const WAITS: &str = "while you were typing. Saving waits for your choice.";
    if clash.mine.is_empty() {
        let was = if clash.theirs.len() == 1 { "A line" } else { "Lines" };
        return format!("{was} that you removed changed elsewhere {WAITS}");
    }
    let was = if clash.mine.len() == 1 { "was" } else { "were" };
    let what = match clash.theirs.is_empty() {
        true => "removed elsewhere",
        false => "also saved from elsewhere",
    };
    format!("{} {was} {what} {WAITS}", capital(&spoken(&clash.mine)))
}

/// Shows what differs between two versions, if their lines belong together one by one.
fn pieces(lines: &[String], others: &[String]) -> Vec<Pieces> {
    let whole = |line: &String| [line.clone(), String::new(), String::new()];
    if lines.len() != others.len() {
        return lines.iter().map(whole).collect();
    }
    let cut = |(line, other): (&String, &String)| {
        let (head, tail) = alike(line, other);
        let end = line.len() - tail;
        [&line[..head], &line[head..end], &line[end..]].map(str::to_owned)
    };
    lines.iter().zip(others).map(cut).collect()
}
