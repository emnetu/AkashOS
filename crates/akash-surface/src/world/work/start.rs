//! What a project shows while no file is open in it: what changed, and the latest commits.

use akash_proto::{
    Change, ChangeKind, HistoryPage, ProjectHistory, ProjectId, ProjectRef, Repository,
};
use leptos::{prelude::*, task::spawn_local};

use super::{service, state::Work};
use crate::canvas::cards::format::Clock;

/// As many commits as tell what was done last.
const COMMITS: usize = 3;

/// The project as the service last told it. It stays while other things show, so the view
/// is there at once when someone comes back to it.
#[derive(Clone, Copy)]
pub struct Start {
    now: RwSignal<Now>,
    asked: StoredValue<u32>,
}

#[derive(Clone, Default, PartialEq)]
struct Now {
    known: Known,
    commits: Vec<Commit>,
}

#[derive(Clone, Default, PartialEq)]
enum Known {
    #[default]
    Asking,
    Repository(Repository),
    /// A folder without one.
    Folder,
    Trouble(String),
}

#[derive(Clone, PartialEq)]
struct Commit {
    id: String,
    subject: String,
    authored_ms: Option<i64>,
}

impl Start {
    pub fn new() -> Self {
        Self {
            now: RwSignal::new(Now::default()),
            asked: StoredValue::new(0),
        }
    }

    fn read(&self, project_id: ProjectId) {
        let turn = self.asked.get_value().wrapping_add(1);
        self.asked.set_value(turn);
        let start = *self;
        let is_old = move || start.asked.get_value() != turn;
        let set = move |change: &dyn Fn(&mut Now)| {
            let mut now = start.now.get_untracked();
            change(&mut now);
            if start.now.with_untracked(|was| *was != now) {
                start.now.set(now);
            }
        };
        spawn_local(async move {
            let project = ProjectRef {
                project_id: project_id.clone(),
            };
            let answer = service::ask::<Repository>("/api/live/repository", &project, None).await;
            if is_old() {
                return;
            }
            let repository = match answer {
                Ok(repository) => repository,
                Err(refused) if refused.status == Some(404) => {
                    return set(&|now| {
                        now.known = Known::Folder;
                        now.commits.clear();
                    });
                }
                // What was known is still better than nothing.
                Err(refused) => {
                    return set(&|now| {
                        if !matches!(now.known, Known::Repository(_)) {
                            now.known = Known::Trouble(refused.message.clone());
                        }
                    });
                }
            };
            set(&|now| {
                let commits = repository.commits.iter().take(COMMITS);
                now.commits = commits
                    .map(|commit| Commit {
                        id: commit.id.clone(),
                        subject: commit.subject.clone(),
                        authored_ms: now
                            .commits
                            .iter()
                            .find(|known| known.id == commit.id)
                            .and_then(|known| known.authored_ms),
                    })
                    .collect();
                now.known = Known::Repository(repository.clone());
            });
            let has_times = start
                .now
                .with_untracked(|now| now.commits.iter().all(|one| one.authored_ms.is_some()));
            if has_times {
                return;
            }
            let question = ProjectHistory {
                project_id,
                start: None,
                path: None,
                line: None,
                allow_private: false,
            };
            let page = service::ask::<HistoryPage>("/api/live/history", &question, None).await;
            if let Ok(page) = page
                && !is_old()
            {
                set(&|now| {
                    for commit in &mut now.commits {
                        let known = page.commits.iter().find(|known| known.id == commit.id);
                        commit.authored_ms = known.map(|known| known.authored_ms);
                    }
                });
            }
        });
    }
}

/// Changed files and the latest commits of a project, with room for so many files. A file
/// opens where it is.
#[component]
pub fn Brief(work: Work, #[prop(into)] room: Signal<usize>) -> impl IntoView {
    let start = work.start;
    let news = work.area.news;
    Effect::new(move |_| {
        news.track();
        if let Some(project) = work.place.project.get() {
            start.read(project);
        }
    });
    let shell = work.area.world.shell;
    let all = RwSignal::new(false);
    let changes = Memo::new(move |_| {
        start.now.with(|now| match &now.known {
            Known::Repository(repository) => repository.changes.clone(),
            _ => Vec::new(),
        })
    });
    let shown = move || {
        let mut changes = changes.get();
        if !all.get() && changes.len() > room.get() {
            changes.truncate(room.get().saturating_sub(1).max(1));
        }
        changes
    };
    let left = move || changes.with(Vec::len) - shown().len();
    let head = move || {
        start.now.with(|now| match &now.known {
            Known::Repository(repository) => {
                let what = match (repository.changes.is_empty(), repository.partial) {
                    (false, _) => "Changed on",
                    (true, false) => "All committed on",
                    (true, true) => "Some files couldn't be compared on",
                };
                let branch = repository.branch.clone();
                let branch = branch.unwrap_or_else(|| "no branch".to_owned());
                Some(view! {
                    <h4>{what} " " <code>{branch}</code></h4>
                })
            }
            _ => None,
        })
    };
    let said = move || {
        start.now.with(|now| match &now.known {
            Known::Asking | Known::Repository(_) => None,
            Known::Folder => Some("This folder has no Git repository.".to_owned()),
            Known::Trouble(message) => Some(message.clone()),
        })
    };
    let commits = Memo::new(move |_| start.now.with(|now| now.commits.clone()));
    let time = move |ms: i64| {
        let clock = Clock {
            now_ms: shell.now_ms.get(),
            offset_min: shell.offset_min,
        };
        clock.stamp(ms)
    };
    view! {
        <section class="w-work-brief" aria-label="What changed">
            {head}
            {move || said().map(|said| view! { <p>{said}</p> })}
            <For each=shown key=|change| format!("{change:?}") let:change>
                <Changed work change />
            </For>
            <Show when=move || { left() > 0 }>
                <button class="link w-work-more" on:click=move |_| all.set(true)>
                    {move || format!("{} more", left())}
                </button>
            </Show>
            <Show when=move || commits.with(|commits| !commits.is_empty())>
                <h4>"Latest commits"</h4>
                <ul>
                    <For each=move || commits.get() key=|one| one.id.clone() let:commit>
                        <li>
                            <time>{move || commit_time(commit.id.as_str(), commits).map(time)}</time>
                            <span>{commit.subject.clone()}</span>
                        </li>
                    </For>
                </ul>
            </Show>
        </section>
    }
}

fn commit_time(id: &str, commits: Memo<Vec<Commit>>) -> Option<i64> {
    commits.with(|commits| commits.iter().find(|one| one.id == id)?.authored_ms)
}

#[component]
fn Changed(work: Work, change: Change) -> impl IntoView {
    let path = change.path;
    let kind = change.unstaged.or(change.staged);
    let mut notes = Vec::new();
    match kind {
        Some(ChangeKind::Added | ChangeKind::Untracked) => notes.push("New"),
        Some(ChangeKind::Deleted) => notes.push("Deleted"),
        Some(ChangeKind::Conflict) => notes.push("Two versions"),
        Some(ChangeKind::Modified) | None => {}
    }
    if change.staged.is_some() {
        notes.push("Staged");
    }
    let note = (!notes.is_empty()).then(|| view! { <small>{notes.join(" · ")}</small> });
    // What is gone can't be opened.
    if kind == Some(ChangeKind::Deleted) {
        return view! { <p class="w-work-change"><code>{path}</code>{note}</p> }.into_any();
    }
    let field = format!("row-{path}");
    let open = {
        let path = path.clone();
        move |_| work.open(&path, None)
    };
    view! {
        <button class="w-work-change" data-field=field on:click=open>
            <code class="link">{path}</code>
            {note}
        </button>
    }
    .into_any()
}
