//! The same two columns and changed words for a file and an agent's review.

use akash_proto::{DiffHunk, DiffLine, DiffLineKind, LineEnding, TextSpan};
use leptos::prelude::*;

use super::{super::areas::grouped, text};

/// A file, with a break wherever the comparison left out unchanged lines.
pub(crate) fn lines(hunks: Vec<DiffHunk>) -> AnyView {
    let mut rows = Vec::new();
    let mut next = None;
    for hunk in hunks {
        if let Some(first) = next
            && hunk.new_start > first
        {
            rows.push(Row::Between((hunk.new_start - first) as usize));
        }
        let count = hunk
            .lines
            .iter()
            .filter(|line| line.new_line.is_some())
            .count();
        next = Some(hunk.new_start + count as u32);
        rows.extend(hunk.lines.into_iter().map(Row::Line));
    }
    read(rows)
}

/// A single block from a review. Its numbers are already absolute.
pub(crate) fn excerpt(lines: Vec<DiffLine>) -> AnyView {
    read(lines.into_iter().map(Row::Line).collect())
}

enum Row {
    Line(DiffLine),
    Between(usize),
}

fn read(rows: Vec<Row>) -> AnyView {
    const PAGE: usize = 100;
    let count = rows.len();
    if count == 0 {
        return view! { <p class="notice">"No lines changed."</p> }.into_any();
    }
    let rows = StoredValue::new(rows);
    let page = RwSignal::new(0_usize);
    let last = (count - 1) / PAGE;
    let body = move || {
        let start = page.get() * PAGE;
        let end = count.min(start + PAGE);
        let lines = rows.with_value(|rows| {
            rows[start..end]
                .iter()
                .map(|item| match item {
                    Row::Line(line) => row(line),
                    Row::Between(n) => {
                        let words = super::spot::quantity(*n, "unchanged line");
                        view! { <div class="evidence" style="padding-left:2ch">{words}</div> }
                            .into_any()
                    }
                })
                .collect_view()
        });
        view! {
            <div class="source" tabindex="0" aria-label="Changed lines"
                style="overflow:auto;max-width:100%;tab-size:4;user-select:text">
                <div style="width:max-content;min-width:100%">{lines}</div>
            </div>
        }
    };
    let controls = (last > 0).then(|| {
        let range = move || {
            let from = page.get() * PAGE;
            format!("Rows {}-{} of {}", grouped(from + 1), grouped(count.min(from + PAGE)), grouped(count))
        };
        view! {
            <div class="change">
                <small aria-live="polite">{range}</small>
                <button class="link" disabled=move || page.get() == 0
                    on:click=move |_| page.update(|i| *i = i.saturating_sub(1))>"Previous rows"</button>
                <button class="link" disabled=move || page.get() == last
                    on:click=move |_| page.update(|i| *i = last.min(*i + 1))>"Next rows"</button>
                <button class="link" disabled=move || page.get() == last
                    on:click=move |_| page.set(last)>"Last rows"</button>
            </div>
        }
    });
    view! { <div class="w-work-diff" style="min-width:0">{controls}{body}</div> }.into_any()
}

fn row(line: &DiffLine) -> AnyView {
    let (class, sign) = match line.kind {
        DiffLineKind::Context => ("hunk", " "),
        DiffLineKind::Removal => ("hunk cut", "-"),
        DiffLineKind::Addition => ("hunk add", "+"),
    };
    let words = parts(&line.text, &line.changed)
        .into_iter()
        .map(|(text, changed)| {
            let text = text.to_owned();
            if changed {
                view! { <mark>{text}</mark> }.into_any()
            } else {
                text.into_any()
            }
        })
        .collect_view();
    let end = match line.ending {
        LineEnding::None => Some("No newline at end of file"),
        LineEnding::CrLf => Some("CRLF"),
        LineEnding::Lf => None,
    };
    view! {
        <div class=class style="grid-template-columns:5ch 5ch 4ch 1fr;text-align:left">
            <span title="Before" style="user-select:none">{line.old_line}</span>
            <span title="After" style="user-select:none">{line.new_line}</span>
            <b style="user-select:none">{sign}</b>
            <code style="color:var(--body);padding-right:2ch">
                {words}
                {end.map(|end| view! { <small style="margin-left:2ch">{end}</small> })}
            </code>
        </div>
    }
    .into_any()
}

/// Offsets count characters, not bytes or the browser's UTF-16 units. Walk forward
/// through the line so even a long line with many marks is only scanned once.
fn parts<'a>(mut text: &'a str, spans: &[TextSpan]) -> Vec<(&'a str, bool)> {
    let mut parts = Vec::new();
    let mut at = 0;
    for span in spans {
        for (end, changed) in [(span.start, false), (span.end, true)] {
            if end > at {
                let units = text::unit(text, (end - at) as usize);
                let (part, rest) = text.split_at(text::byte(text, units));
                parts.push((part, changed));
                text = rest;
                at = end;
            }
        }
    }
    if !text.is_empty() {
        parts.push((text, false));
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_after_a_surrogate_pair_keep_tabs_and_untrusted_text() {
        let spans = [TextSpan { start: 2, end: 5 }, TextSpan { start: 6, end: 9 }];
        assert_eq!(
            parts("\u{1f34a}\tred <b>!", &spans),
            [
                ("\u{1f34a}\t", false),
                ("red", true),
                (" ", false),
                ("<b>", true),
                ("!", false)
            ]
        );
    }
}
