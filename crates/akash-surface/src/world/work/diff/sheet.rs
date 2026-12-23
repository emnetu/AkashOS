//! A window onto one comparison. Even an expanded gap only draws the rows near the view.

use akash_proto::{DiffKind, FileDiff, OpenFile, ProjectFile};
use leptos::{html, prelude::*, task::spawn_local};

use super::{
    super::{service, spot::quantity, state::Work, text::Target},
    Row, Source, painted, reveal, rows, word_note,
};

const BLOCK: usize = 16;
const WINDOW: usize = 5 * BLOCK;

#[derive(Clone, Copy)]
struct Sheet {
    work: Work,
    path: StoredValue<String>,
    source: Source,
    deleted: bool,
    rows: StoredValue<Vec<Row>>,
    version: RwSignal<usize>,
    busy: RwSignal<bool>,
    trouble: RwSignal<Option<String>>,
    node: NodeRef<html::Div>,
}

pub(super) fn file(work: Work, file: &FileDiff) -> AnyView {
    let rows = rows(file.hunks.clone());
    let note = word_note(&rows);
    let sheet = Sheet {
        work,
        path: StoredValue::new(file.path.clone()),
        source: Source::new(&file.path),
        deleted: file.kind == DiffKind::Deleted,
        rows: StoredValue::new(rows),
        version: RwSignal::new(0),
        busy: RwSignal::new(false),
        trouble: RwSignal::new(None),
        node: NodeRef::new(),
    };
    let node = sheet.node;
    let first = RwSignal::new(0_usize);
    let count = move || {
        sheet.version.track();
        sheet.rows.with_value(Vec::len)
    };
    let scroll = move |_| {
        let Some(node) = node.get_untracked() else {
            return;
        };
        let height = node.scroll_height().max(1) as usize;
        let length = sheet.rows.with_value(Vec::len);
        let top = (node.scroll_top().max(0) as f64 * length as f64 / height as f64) as usize;
        let start = (top / BLOCK).saturating_sub(1) * BLOCK;
        if first.get_untracked() != start {
            // Removing the focused row would hand Alt Up/Down back to the browser.
            if let Some(active) = document().active_element()
                && node.contains(Some(&active))
                && let Some(field) = active.get_attribute("data-field")
                && let Some(at) = field.strip_prefix("change-").and_then(|n| n.parse().ok())
                && !(start..start + WINDOW).contains(&at)
            {
                let _ = node.focus();
            }
            first.set(start);
        }
    };
    let visible = move || {
        let version = sheet.version.get();
        let start = first.get();
        (start..count().min(start + WINDOW)).map(move |at| (version, at))
    };
    view! {
        {note.map(|note| view! { <p class="notice">{note}</p> })}
        {move || sheet.trouble.get().map(|why| view! { <p class="notice" role="alert">{why}</p> })}
        <div class="source w-work-lines" node_ref=node tabindex="0" data-field="changes"
            aria-label="Changed lines" aria-busy=move || sheet.busy.get().to_string()
            style="tab-size:4;overflow-anchor:none" on:scroll=scroll>
            <div style="min-width:100%;width:max-content"
                style:height=move || format!("{}lh", count())
                style:padding-top=move || format!("{}lh", first.get())>
                <For each=visible key=|&key| key children=move |(_, at)| sheet.draw(at) />
            </div>
        </div>
    }
    .into_any()
}

impl Sheet {
    fn draw(self, at: usize) -> AnyView {
        self.rows.with_value(|rows| match &rows[at] {
            Row::Between { count, .. } => {
                let label = quantity(*count as usize, "line");
                view! {
                    <button class="link" disabled=self.busy data-field=format!("change-{at}")
                        style="display:block;height:1lh;padding-left:2ch"
                        on:click=move |_| self.expand(at)>
                        "Show what's between " <small>{label}</small>
                    </button>
                }
                .into_any()
            }
            Row::Line {
                line,
                to,
                changed_ending,
            } => {
                let row = painted(self.source, line, *changed_ending);
                if self.deleted {
                    return row;
                }
                let target = Target {
                    line: *to,
                    column: None,
                    length: 0,
                };
                let title = match line.new_line {
                    Some(n) => format!("See line {n} in file"),
                    None => "See where this line was removed".into(),
                };
                let open = move |_| self.work.open(&self.path.get_value(), Some(target));
                view! {
                    <button style="display:block;width:100%;height:1lh;user-select:text"
                        title=title data-field=format!("change-{at}") on:click=open>
                        {row}
                    </button>
                }
                .into_any()
            }
        })
    }

    fn expand(self, at: usize) {
        let Some(project_id) = self.work.project() else {
            self.trouble
                .set(Some("That project isn't open in this window.".into()));
            return;
        };
        let request = OpenFile {
            project_id,
            path: self.path.get_value(),
            allow_private: false,
        };
        self.trouble.set(None);
        if let Some(node) = self.node.get_untracked() {
            let _ = node.focus();
        }
        self.busy.set(true);
        spawn_local(async move {
            let result = service::ask::<ProjectFile>("/api/live/read", &request, None).await;
            // Turning to another file or closing the comparison drops this sheet.
            if self.busy.try_set(false).is_some() {
                return;
            }
            let result = match result {
                Ok(saved) => self
                    .rows
                    .try_update_value(|rows| reveal(rows, at, &saved.text)),
                Err(refused) => return self.trouble.set(Some(refused.message)),
            };
            match result {
                Some(Ok(())) => self.version.update(|n| *n += 1),
                Some(Err(message)) => self.trouble.set(Some(message.into())),
                None => {}
            }
        });
    }
}
