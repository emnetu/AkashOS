//! The project reply contains small comparisons. Ask for a larger one only when it opens.

use std::sync::Arc;

use akash_proto::{
    CompareProject, Comparison, DiffHunk, DiffIssue, DiffKind, FileDiff, ProjectDiff,
};
use leptos::{prelude::*, task::spawn_local};
use web_sys::AbortController;

use super::{
    super::{
        service,
        spot::quantity,
        state::{File, State, Work},
    },
    sheet,
};

fn header(work: Work, path: Option<&str>, places: usize) -> AnyView {
    let name = path.unwrap_or("Changes since the last commit").to_owned();
    let count = (places > 0).then(|| quantity(places, "place"));
    view! {
        <header class="line">
            <h3 class="w-work-path" aria-live="polite"><code title=name>{name.clone()}</code></h3>
            <small>{count}</small>
            <span class="line tail">
                <button class="link" on:click=move |_| work.area.world.escape()>
                    "Back " <kbd>"Esc"</kbd>
                </button>
                <button class="link" aria-label="Close comparison"
                    on:click=move |_| work.close_comparison()>"Close"</button>
            </span>
        </header>
    }
    .into_any()
}

fn notice(message: impl Into<String>) -> AnyView {
    view! { <p class="notice" role="status">{message.into()}</p> }.into_any()
}

pub(super) fn status(work: Work, path: Option<&str>, message: impl Into<String>) -> AnyView {
    view! { {header(work, path, 0)}{notice(message)} }.into_any()
}

pub(super) fn load(
    work: Work,
    path: Option<String>,
    draw: impl Fn(Arc<ProjectDiff>) -> AnyView + Send + Sync + 'static,
) -> AnyView {
    let Some(project_id) = work.project() else {
        return status(
            work,
            path.as_deref(),
            "That project isn't open in this window.",
        );
    };
    let Ok(stop) = AbortController::new() else {
        return status(
            work,
            path.as_deref(),
            "The browser could not start the comparison.",
        );
    };
    let signal = stop.signal();
    let stop = StoredValue::new_local(stop);
    on_cleanup(move || stop.with_value(AbortController::abort));
    let answer = RwSignal::new(None);
    let opening = path.clone();
    spawn_local(async move {
        let request = CompareProject {
            project_id,
            path,
            comparison: Comparison::Working,
            allow_private: false,
        };
        let result = service::ask::<ProjectDiff>("/api/live/diff", &request, Some(&signal)).await;
        if !signal.aborted() {
            answer.try_set(Some(result.map(Arc::new).map_err(|e| e.message)));
        }
    });
    (move || match answer.get() {
        None => status(
            work,
            opening.as_deref(),
            "Comparing saved files with the last commit...",
        ),
        Some(Err(why)) => status(work, opening.as_deref(), why),
        Some(Ok(project)) => draw(project),
    })
    .into_any()
}

/// A file can speak for its own problem. Don't put a warning about another file
/// over every comparison, or mistake a deferred preview for an incomplete scan.
pub(super) fn incomplete(project: &ProjectDiff) -> Option<String> {
    let issue = if project.reasons.contains(&DiffIssue::ScanLimit) {
        Some("The project was too large to check every file. There may be more changes.")
    } else if project.reasons.contains(&DiffIssue::Inaccessible) {
        Some("Some paths couldn't be read. There may be more changes.")
    } else if project.partial && project.files.is_empty() {
        Some("The project couldn't be compared in full.")
    } else {
        None
    };
    match (issue, akash_proto::git_skipped(project.skipped)) {
        (Some(issue), Some(note)) => Some(format!("{issue} {note}.")),
        (None, Some(note)) => Some(format!("{note}.")),
        (issue, None) => issue.map(str::to_owned),
    }
}

pub(super) fn show(work: Work, file: &FileDiff) -> AnyView {
    if file.issue != Some(DiffIssue::FileRequired) {
        return draw(work, file);
    }
    one(
        work,
        file.path.clone(),
        "This file no longer has the same changes. Compare again to update the list.",
    )
}

pub(super) fn saved(work: Work, file: File) -> AnyView {
    one(
        work,
        file.path.get_value(),
        "No saved change is listed for this file.",
    )
}

fn one(work: Work, path: String, absent: &'static str) -> AnyView {
    load(work, Some(path.clone()), move |project| {
        match project
            .files
            .iter()
            .find(|f| f.path == path || f.old_path.as_ref() == Some(&path))
        {
            Some(file) => draw(work, file),
            None => status(
                work,
                Some(&path),
                incomplete(&project).as_deref().unwrap_or(absent),
            ),
        }
    })
}

type Changes = Option<Result<Arc<Vec<DiffHunk>>, String>>;

fn edits(file: File, visible: impl Fn() -> bool + Send + Sync + 'static) -> Memo<Changes> {
    Memo::new(move |was: Option<&Changes>| {
        // The editor covers the comparison. Keep its scroll and expanded lines, but
        // unsubscribe from typing until the person comes back.
        if !visible() {
            return was.cloned().flatten();
        }
        Some(match file.state.get() {
            State::Loading => return None,
            State::Refused(why) => Err(why.message),
            State::Ready if file.gone.get() => {
                Err("The saved file was deleted. Your draft is still in the editor.".into())
            }
            State::Ready => file.differences().map(Arc::new).map_err(|e| e.to_string()),
        })
    })
}

pub(super) fn draft(work: Work, file: File) -> AnyView {
    let parts = edits(file, move || {
        work.reading.open.get() && work.current.with(Option::is_none)
    });
    let path = file.path.get_value();
    (move || match parts.get() {
        None => status(work, Some(&path), "Opening the saved file..."),
        Some(Err(why)) => status(work, Some(&path), why),
        Some(Ok(hunks)) if hunks.is_empty() => {
            status(work, Some(&path), "No unsaved changes in this file.")
        }
        Some(Ok(hunks)) => {
            let title = header(work, Some(&path), hunks.len());
            view! { {title}{sheet::draft(work, file, hunks)} }.into_any()
        }
    })
    .into_any()
}

fn draw(work: Work, file: &FileDiff) -> AnyView {
    let title = header(work, Some(&file.path), file.hunks.len());
    let words = description(file).map(notice);
    let lines = (!file.hunks.is_empty()).then(|| sheet::file(work, file));
    view! { {title}{words}{lines} }.into_any()
}

/// What the lines of a file don't say about it.
pub(super) fn description(file: &FileDiff) -> Option<String> {
    let renamed = file.old_path.as_deref();
    if let Some(issue) = file.issue {
        let reason = match issue {
            DiffIssue::Private => "its name looks private, so its contents stay hidden",
            DiffIssue::Binary => "it's a binary file, so there are no text lines to compare",
            DiffIssue::NotUtf8 => "its text isn't in UTF-8",
            DiffIssue::Link => "it's a link and AkashOS doesn't follow links",
            DiffIssue::Submodule => "it's a separate Git project",
            DiffIssue::Conflict => "Git has a conflict here, with more than one version",
            DiffIssue::TooLarge => "it's too large to compare here",
            DiffIssue::Inaccessible => "it couldn't be read",
            DiffIssue::ScanLimit => "the project scan reached its limit",
            DiffIssue::FileRequired => "the service didn't return its lines",
        };
        let what = match (file.kind, renamed) {
            (DiffKind::Deleted, _) => "This file was deleted".into(),
            (_, Some(old)) => format!("This file was renamed from {old}"),
            _ => "No comparison".into(),
        };
        return Some(format!("{what}: {reason}."));
    }
    if let Some(old) = renamed {
        return Some(format!("Renamed from {old}."));
    }
    let words = match file.kind {
        DiffKind::Deleted if file.hunks.is_empty() => "This empty file was deleted.",
        DiffKind::Deleted => "This file was deleted, so only the old lines are shown.",
        DiffKind::Added if file.hunks.is_empty() => "This empty file is new.",
        DiffKind::Added => "This file is new.",
        DiffKind::LineEndings => "Only the line endings differ.",
        DiffKind::Modified if file.old_executable != file.new_executable => {
            if file.new_executable == Some(true) {
                "This file can now run as a program."
            } else {
                "This file can no longer run as a program."
            }
        }
        DiffKind::Unavailable => "This file couldn't be compared.",
        _ if file.hunks.is_empty() => "No lines differ.",
        _ => return None,
    };
    Some(words.into())
}

#[cfg(test)]
mod tests {
    use super::super::super::text::{How, Spot, Text};
    use super::*;

    #[test]
    fn a_covered_comparison_waits_for_the_editor_then_follows_the_draft_and_disk() {
        let owner = Owner::new();
        owner.set();
        let file = File::new(1, "pier.rs");
        file.begin(Text::new("quay\n"));
        file.state.set(State::Ready);
        let visible = RwSignal::new(true);
        let changes = edits(file, move || visible.get());
        let read = || changes.get_untracked().unwrap().unwrap();
        assert!(read().is_empty());
        visible.set(false);
        let start = Spot::new(0, 0);
        file.write(start, start, "// ", How::Typed);
        assert!(read().is_empty());
        visible.set(true);
        let hunks = read();
        assert_eq!(hunks[0].lines[1].text, "// quay");
        file.take_back(&hunks[0]);
        assert!(read().is_empty());
        file.undo();
        assert!(*read() == *hunks);
        file.saved(file.text.with_value(|text| text.lines().to_vec()));
        assert!(read().is_empty());
        file.gone.set(true);
        assert!(changes.get_untracked().unwrap().is_err());
    }
}
