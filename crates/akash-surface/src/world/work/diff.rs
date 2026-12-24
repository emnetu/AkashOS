//! The same two columns and changed words for a file and an agent's review.

mod changes;
mod project;
mod sheet;

use akash_proto::{
    Deed, DiffHunk, DiffLine, DiffLineKind, FileDiff, LineEnding, Offer, ProjectId, TextSpan,
};
use leptos::prelude::*;

use super::{super::areas::grouped, Area, Thing, Words, World, state::Work, syntax, text};

pub(super) const FIELD: &str = "comparison";
const PAGE: usize = 100;

#[derive(Clone, Copy)]
pub struct Reading {
    /// Keep the comparison mounted behind a file opened from one of its lines.
    pub(super) open: RwSignal<bool>,
    wanted: RwSignal<Option<String>>,
}

impl Reading {
    pub(super) fn new() -> Self {
        Self {
            open: RwSignal::new(false),
            wanted: RwSignal::new(None),
        }
    }

    pub(super) fn start(self, path: Option<String>) {
        self.wanted.set(path);
        self.open.set(true);
    }

    pub(super) fn draw(self, world: World, thing: Thing) -> AnyView {
        let Some(place) = thing.place.and_then(|key| world.place(key)) else {
            return view! { <p class="notice">"That project isn't open in this window."</p> }
                .into_any();
        };
        project::draw(Area::of(world).work(place), thing, self.wanted)
    }
}

pub(super) fn open(work: Work) {
    let world = work.area.world;
    match work.project() {
        Some(project) => world.run(Deed::Compare {
            project,
            path: None,
        }),
        None => world.trouble("That project isn't open in this window."),
    }
}

pub(super) fn offer(words: &Words, project: &ProjectId) -> Option<Offer> {
    const QUESTION: &str = "What did I change?";
    const IN: &str = "compare changes in ";
    let path = words
        .text
        .split_at_checked(IN.len())
        .filter(|(prefix, _)| prefix.eq_ignore_ascii_case(IN))
        .map(|(_, name)| name.trim().to_owned());
    let label = if let Some(path) = &path {
        format!("Compare changes in {path}")
    } else if words.fit(QUESTION) {
        QUESTION.to_owned()
    } else if words.fit("Compare changes") || words.fit("Show diff") {
        "Compare changes".to_owned()
    } else {
        return None;
    };
    Some(Offer {
        label,
        effect: "Compare saved files with the last commit".into(),
        way_back: true,
        deed: Deed::Compare {
            project: project.clone(),
            path,
        },
    })
}

/// The rows in a comparison or a review share one observer for this path.
#[derive(Clone, Copy)]
pub(crate) struct Source {
    painter: StoredValue<syntax::Painter, LocalStorage>,
    wrap: bool,
}

impl Source {
    pub(crate) fn new(path: &str) -> Self {
        Self {
            painter: StoredValue::new_local(syntax::paint(path)),
            wrap: false,
        }
    }
}

pub(crate) fn paint(row: web_sys::Element, source: Source) {
    source.painter.with_value(|painter| painter.row(&row));
    let row = StoredValue::new_local(row);
    on_cleanup(move || {
        source.painter.try_with_value(|painter| {
            row.try_with_value(|row| painter.forget(row));
        });
    });
}

/// A file, with a break wherever the comparison left out unchanged lines.
pub(crate) fn lines_for(path: &str, hunks: Vec<DiffHunk>) -> AnyView {
    read(path, rows(hunks))
}

/// The room to keep before a file is drawn. Count the first page without copying
/// its text. Only the window knows how many times a long line will wrap.
pub(super) fn rows_for(file: &FileDiff) -> usize {
    let notice = usize::from(changes::description(file).is_some());
    let mut count = 0;
    let mut next = None;
    let mut note = false;
    for hunk in &file.hunks {
        if next.is_some_and(|new| hunk.new_start > new) {
            count += 1;
        }
        let mut new = hunk.new_start;
        for line in &hunk.lines {
            if count >= PAGE {
                return notice + usize::from(note) + PAGE + 1;
            }
            count += 1;
            note |= line.words_omitted;
            new += u32::from(line.new_line.is_some());
        }
        next = Some(new);
    }
    notice + usize::from(note) + count
}

/// The pull request scrolls as one page. Keep earlier rows and their selection
/// mounted when the person asks for more of this file.
pub(super) fn file_for(file: &FileDiff) -> AnyView {
    let words = changes::description(file);
    let words = words.map(|words| view! { <p class="notice">{words}</p> });
    if file.hunks.is_empty() {
        return words.into_any();
    }
    let source = Source {
        wrap: true,
        ..Source::new(&file.path)
    };
    let rows = rows(file.hunks.clone());
    let count = rows.len();
    let rows = StoredValue::new(rows);
    let shown = RwSignal::new(count.min(PAGE));
    let draw = move |start| {
        rows.with_value(|rows| {
            let page = &rows[start..count.min(start + PAGE)];
            (word_note(page), lines(source, page))
        })
    };
    let more = move || (count - shown.get()).min(PAGE);
    view! {
        {words}
        <div class="source" style="min-width:0;tab-size:4;user-select:text">
            <For each=move || (0..shown.get()).step_by(PAGE) key=|&start| start children=draw />
        </div>
        <Show when=move || { more() > 0 }>
            <button class="link" style="overflow-anchor:none" on:mousedown=super::head::stay
                on:click=move |_| shown.update(|n| *n = count.min(*n + PAGE))>
                {move || format!("Show {} more", more())}
            </button>
        </Show>
    }
    .into_any()
}

/// A single block from a review. Its numbers are already absolute.
pub(crate) fn excerpt_for(path: &str, lines: Vec<DiffLine>) -> AnyView {
    let hunk = DiffHunk {
        old_start: lines.iter().find_map(|l| l.old_line).unwrap_or(1),
        new_start: lines.iter().find_map(|l| l.new_line).unwrap_or(1),
        lines,
    };
    lines_for(path, vec![hunk])
}

enum Row {
    Line {
        line: DiffLine,
        to: u32,
        changed_ending: bool,
    },
    Between {
        old: u32,
        new: u32,
        count: u32,
    },
}

/// A removal leads to its replacement, or to the place it left in the file.
fn rows(hunks: Vec<DiffHunk>) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut next = None::<(u32, u32)>;
    for hunk in hunks {
        if let Some((old, new)) = next
            && hunk.new_start > new
        {
            rows.push(Row::Between {
                old,
                new,
                count: hunk.new_start - new,
            });
        }
        let (mut old, mut new) = (hunk.old_start, hunk.new_start);
        let mut removed = rows.len();
        for line in hunk.lines {
            let mut changed_ending = false;
            if line.kind == DiffLineKind::Addition
                && let Some(Row::Line {
                    to,
                    line: before,
                    changed_ending: was,
                }) = rows.get_mut(removed)
                && before.kind == DiffLineKind::Removal
            {
                *to = new;
                changed_ending = before.ending != line.ending && before.text == line.text;
                *was = changed_ending;
                removed += 1;
            }
            let to = new;
            old += u32::from(line.old_line.is_some());
            new += u32::from(line.new_line.is_some());
            if line.kind == DiffLineKind::Context {
                removed = rows.len() + 1;
            }
            rows.push(Row::Line {
                line,
                to,
                changed_ending,
            });
        }
        next = Some((old, new));
    }
    rows
}

fn ending(ending: text::Ending) -> LineEnding {
    match ending {
        text::Ending::None => LineEnding::None,
        text::Ending::Lf => LineEnding::Lf,
        text::Ending::CrLf => LineEnding::CrLf,
    }
}

/// Fill just the requested break. Never splice a different saved version into the
/// comparison when the lines on either side have moved.
fn reveal(rows: &mut Vec<Row>, at: usize, saved: &str) -> Result<(), &'static str> {
    const STALE: &str = "The saved file changed. Compare again to see its current lines.";
    let Some(&Row::Between { old, new, count }) = rows.get(at) else {
        return Err(STALE);
    };
    let (lines, marked) = text::split(saved);
    for item in rows.iter() {
        if let Row::Line { line, .. } = item
            && let Some(n) = line.new_line
        {
            let Some(current) = lines.get(n as usize - 1) else {
                return Err(STALE);
            };
            let expected = if n == 1 && marked {
                line.text.strip_prefix('\u{feff}').ok_or(STALE)?
            } else {
                &line.text
            };
            if current.text.as_ref() != expected || ending(current.ending) != line.ending {
                return Err(STALE);
            }
        }
    }
    let start = new as usize - 1;
    let between = lines.get(start..start + count as usize).ok_or(STALE)?;
    let context = (0..count).zip(between).map(|(i, line)| Row::Line {
        to: new + i,
        changed_ending: false,
        line: DiffLine::new(
            &line.text,
            ending(line.ending),
            Some(old + i),
            Some(new + i),
        ),
    });
    rows.splice(at..=at, context);
    Ok(())
}

fn word_note(rows: &[Row]) -> Option<impl IntoView + use<>> {
    rows.iter()
        .any(|row| matches!(row, Row::Line { line, .. } if line.words_omitted))
        .then(|| view! { <small>"Some changes are too large to mark individual words."</small> })
}

fn lines(source: Source, rows: &[Row]) -> impl IntoView + use<> {
    rows.iter()
        .map(|item| match item {
            Row::Line {
                line,
                changed_ending,
                ..
            } => painted(source, line, *changed_ending),
            Row::Between { count, .. } => {
                let words = super::spot::quantity(*count as usize, "unchanged line");
                view! { <div class="evidence" style="padding-left:2ch">{words}</div> }.into_any()
            }
        })
        .collect_view()
}

fn read(path: &str, rows: Vec<Row>) -> AnyView {
    let count = rows.len();
    if count == 0 {
        return view! { <p class="notice">"No lines changed."</p> }.into_any();
    }
    let source = Source::new(path);
    let rows = StoredValue::new(rows);
    let page = RwSignal::new(0_usize);
    let last = (count - 1) / PAGE;
    let body = move || {
        let start = page.get() * PAGE;
        let end = count.min(start + PAGE);
        let (note, lines) = rows.with_value(|rows| {
            let page = &rows[start..end];
            (word_note(page), lines(source, page))
        });
        view! {
            {note}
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

fn painted(source: Source, line: &DiffLine, changed_ending: bool) -> AnyView {
    let (class, sign) = match line.kind {
        DiffLineKind::Context => ("hunk", " "),
        DiffLineKind::Removal => ("hunk cut", "-"),
        DiffLineKind::Addition => ("hunk add", "+"),
    };
    let words = parts(&line.text, &line.changed)
        .into_iter()
        .map(|(text, changed)| {
            let text = source_text(text);
            if changed {
                view! { <mark>{text}</mark> }.into_any()
            } else {
                text
            }
        })
        .collect_view();
    let end = label(line.ending, changed_ending);
    view! {
        <span class=class style="grid-template-columns:5ch 5ch 4ch 1fr;text-align:left"
            style:align-items=source.wrap.then_some("baseline")>
            <span title="Before" style="user-select:none">{line.old_line}</span>
            <span title="After" style="user-select:none">{line.new_line}</span>
            <b style="user-select:none">{sign}</b>
            <code style="color:var(--body);padding-right:2ch"
                style:min-width=source.wrap.then_some("0")
                style:white-space=source.wrap.then_some("break-spaces")
                style:overflow-wrap=source.wrap.then_some("anywhere")>
                <span use:paint=source>{words}</span>
                {end.map(|end| view! { <small style="margin-left:2ch">{end}</small> })}
            </code>
        </span>
    }
    .into_any()
}

/// Keep the original character in the selection and the syntax ranges. The
/// browser draws its name outside the text, isolated from the surrounding code.
pub(crate) fn source_text(text: &str) -> AnyView {
    let pieces = glyphs(text);
    if pieces.is_empty() {
        return text.to_owned().into_any();
    }
    pieces
        .into_iter()
        .map(|(original, label)| {
            let original = original.to_owned();
            match label {
                Some(label) => view! {
                    <bdi dir="ltr" data-codepoint=label>{original}</bdi>
                }
                .into_any(),
                None => original.into_any(),
            }
        })
        .collect_view()
        .into_any()
}

fn glyphs(text: &str) -> Vec<(&str, Option<String>)> {
    let mut pieces = Vec::new();
    let mut start = 0;
    for (at, c) in text.char_indices() {
        let Some(label) = syntax::invisible(c) else {
            continue;
        };
        if start < at {
            pieces.push((&text[start..at], None));
        }
        // Don't turn a line full of controls into hundreds of thousands of DOM nodes.
        if pieces.len() >= 128 {
            let rest = &text[at..];
            let mut shown = String::new();
            for c in rest.chars() {
                if let Some(name) = syntax::invisible(c) {
                    shown.push('[');
                    shown.push_str(&name);
                    shown.push(']');
                } else {
                    shown.push(c);
                }
            }
            pieces.push((rest, Some(shown)));
            return pieces;
        }
        start = at + c.len_utf8();
        pieces.push((&text[at..start], Some(label)));
    }
    if start != 0 && start < text.len() {
        pieces.push((&text[start..], None));
    }
    pieces
}

fn label(ending: LineEnding, changed: bool) -> Option<&'static str> {
    match (ending, changed) {
        (LineEnding::None, _) => Some("No newline at end of file"),
        (LineEnding::CrLf, true) => Some("CRLF"),
        (LineEnding::Lf, true) => Some("LF"),
        _ => None,
    }
}

/// Offsets count characters, not bytes or the browser's UTF-16 units. Walk forward
/// through the line so even a long line with many marks is only scanned once.
fn parts<'a>(mut text: &'a str, spans: &[TextSpan]) -> Vec<(&'a str, bool)> {
    let mut parts = Vec::new();
    let mut at = 0;
    for span in spans {
        for (end, changed) in [(span.start, false), (span.end, true)] {
            if end > at {
                let next = text.char_indices().nth((end - at) as usize);
                let (part, rest) = text.split_at(next.map_or(text.len(), |(byte, _)| byte));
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
    fn asking_compares_the_project_or_a_case_sensitive_path() {
        let project = ProjectId("open".into());
        let ask = |words| offer(&Words::new(words), &project).map(|o| o.deed);
        assert!(matches!(
            ask("what did I change"),
            Some(Deed::Compare { path: None, .. })
        ));
        assert!(matches!(ask("Compare changes in Src/Map.rs"),
            Some(Deed::Compare { path: Some(path), .. }) if path == "Src/Map.rs"));
        assert!(ask("what did I change the name to").is_none());
    }

    fn change(old: Option<u32>, new: Option<u32>, text: &str) -> DiffLine {
        DiffLine::new(text, LineEnding::Lf, old, new)
    }

    #[test]
    fn a_pull_file_reserves_its_initial_lines_gaps_and_notices() {
        let mut file = FileDiff {
            path: "map.rs".into(),
            old_path: None,
            kind: akash_proto::DiffKind::Modified,
            old_executable: None,
            new_executable: None,
            hunks: vec![],
            issue: Some(akash_proto::DiffIssue::Binary),
        };
        assert_eq!(rows_for(&file), 1);
        file.issue = None;
        let following = |from| DiffHunk {
            old_start: from,
            new_start: from,
            lines: (from..from + 98)
                .map(|n| change(Some(n), Some(n), "kept"))
                .collect(),
        };
        file.hunks = vec![
            DiffHunk {
                old_start: 1,
                new_start: 1,
                lines: vec![change(Some(1), None, "old"), change(None, Some(1), "new")],
            },
            following(2),
        ];
        assert_eq!(rows_for(&file), 100);
        file.hunks[1] = following(3);
        file.hunks[1].lines.last_mut().unwrap().words_omitted = true;
        // The gap puts the omitted words on the next page. Only the button is new.
        assert_eq!(rows_for(&file), 101);
        file.hunks[0].lines[0].words_omitted = true;
        file.old_path = Some("plan.rs".into());
        assert_eq!(rows_for(&file), 103);
    }

    #[test]
    fn only_a_changed_terminator_or_missing_final_newline_gets_a_label() {
        use LineEnding::{CrLf, Lf};
        let rows = rows(vec![DiffHunk {
            old_start: 1,
            new_start: 1,
            lines: vec![
                DiffLine::new("kept", CrLf, Some(1), Some(1)),
                DiffLine::new("old", Lf, Some(2), None),
                DiffLine::new("same", CrLf, Some(3), None),
                DiffLine::new("new", CrLf, None, Some(2)),
                DiffLine::new("same", Lf, None, Some(3)),
                DiffLine::new("added", CrLf, None, Some(4)),
                DiffLine::new("last", LineEnding::None, None, Some(5)),
            ],
        }]);
        let labels: Vec<_> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Line {
                    line,
                    changed_ending,
                    ..
                } => label(line.ending, *changed_ending),
                Row::Between { .. } => None,
            })
            .collect();
        assert_eq!(labels, ["CRLF", "LF", "No newline at end of file"]);
    }

    #[test]
    fn a_gap_keeps_both_numberings_and_rejects_moved_lines() {
        let mut rows = rows(vec![
            DiffHunk {
                old_start: 1,
                new_start: 1,
                lines: vec![
                    change(Some(1), None, "old"),
                    change(Some(2), None, "two"),
                    change(None, Some(1), "first"),
                    change(None, Some(2), "second"),
                    change(None, Some(3), "third"),
                ],
            },
            DiffHunk {
                old_start: 5,
                new_start: 6,
                lines: vec![change(None, Some(6), "end")],
            },
        ]);
        assert!(matches!(rows[1], Row::Line { to: 2, .. }));
        assert!(matches!(
            rows[5],
            Row::Between {
                old: 3,
                new: 4,
                count: 2
            }
        ));
        assert!(reveal(&mut rows, 5, "first\nsecond\nthird\nmoved\nend\n").is_err());
        reveal(&mut rows, 5, "first\nsecond\nthird\na\r\nb\nend\n").unwrap();
        let Row::Line { line, .. } = &rows[5] else {
            panic!()
        };
        assert_eq!((line.old_line, line.new_line), (Some(3), Some(4)));
        assert_eq!(line.ending, LineEnding::CrLf);
        assert!(matches!(rows[6], Row::Line { to: 5, .. }));
        assert!(matches!(rows[7], Row::Line { to: 6, .. }));
    }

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

    #[test]
    fn controls_have_names_inside_changed_words_but_copy_as_the_original_text() {
        let code = "a\u{200b}b\u{202e}abc\u{202c}\u{2066}\u{feff}\u{e0041}";
        let pieces = glyphs(code);
        assert_eq!(pieces.iter().map(|p| p.0).collect::<String>(), code);
        assert_eq!(
            pieces
                .iter()
                .filter_map(|p| p.1.as_deref())
                .collect::<Vec<_>>(),
            ["U+200B", "U+202E", "U+202C", "U+2066", "U+FEFF", "U+E0041"]
        );
        assert!(glyphs("\tlet x = \"\u{1f34a}\";").is_empty());
        let dense = "x\u{200d}".repeat(1_000);
        let pieces = glyphs(&dense);
        assert!(pieces.len() <= 130);
        assert_eq!(pieces.iter().map(|p| p.0).collect::<String>(), dense);
        assert!(
            pieces
                .last()
                .unwrap()
                .1
                .as_deref()
                .unwrap()
                .ends_with("[U+200D]")
        );
    }
}
