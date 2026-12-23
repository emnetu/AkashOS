//! What a project shows while no file is open in it: what changed, and the latest commits.

use akash_proto::{
    Change, ChangeKind, HistoryPage, ProjectHistory, ProjectId, ProjectRef, Repository,
};
use leptos::{prelude::*, task::spawn_local};

use super::{service, state::Work};
use crate::canvas::cards::format::Clock;

/// As many commits as tell what was done last.
const COMMITS: usize = 3;
/// What happens within this time leads to one more look, not to many.
const GATHER_MS: i32 = 400;

/// The project as the service last told it. It stays while other things show, so the view
/// is there at once when someone comes back to it.
#[derive(Clone, Copy)]
pub struct Start {
    now: RwSignal<Now>,
    /// The project to look at, and how often something happened in it.
    asked: StoredValue<(u32, Option<ProjectId>)>,
    looking: StoredValue<bool>,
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
            asked: StoredValue::new((0, None)),
            looking: StoredValue::new(false),
        }
    }

    /// Whether there is anything to compare a file with. Nobody may have looked yet.
    pub fn has_commits(&self) -> bool {
        self.now
            .with(|now| !matches!(now.known, Known::Folder | Known::Trouble(_)))
    }

    /// Looks at the project, or once more when the look that goes on is done. The service
    /// looks into one repository at a time, so nothing here asks twice at once.
    fn read(&self, project_id: ProjectId) {
        self.asked
            .update_value(|asked| *asked = (asked.0.wrapping_add(1), Some(project_id)));
        if self.looking.get_value() {
            return;
        }
        self.looking.set_value(true);
        let start = *self;
        spawn_local(async move {
            while let Some((turn, Some(project_id))) = start.asked.try_get_value() {
                start.look(project_id).await;
                let is_done = start.asked.try_with_value(|asked| asked.0 == turn);
                if is_done != Some(false) {
                    break;
                }
                service::wait(GATHER_MS).await;
            }
            start.looking.try_set_value(false);
        });
    }

    async fn look(&self, project_id: ProjectId) {
        let project = ProjectRef {
            project_id: project_id.clone(),
        };
        let repository = loop {
            let path = "/api/live/repository";
            match service::ask::<Repository>(path, &project, None).await {
                Ok(repository) => break repository,
                // A look at a very large project makes everybody else wait.
                Err(refused) if refused.status == Some(429) => {}
                Err(refused) if refused.status == Some(404) => {
                    return self.set(|now| {
                        now.known = Known::Folder;
                        now.commits.clear();
                    });
                }
                // What was known is still better than nothing.
                Err(refused) => {
                    return self.set(|now| {
                        if !matches!(now.known, Known::Repository(_)) {
                            now.known = Known::Trouble(refused.message);
                        }
                    });
                }
            }
        };
        self.set(|now| {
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
            now.known = Known::Repository(repository);
        });
        let is_dated = |now: &Now| now.commits.iter().all(|one| one.authored_ms.is_some());
        if self.now.try_with_untracked(is_dated) != Some(false) {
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
        if let Ok(page) = page {
            self.set(|now| {
                for commit in &mut now.commits {
                    let known = page.commits.iter().find(|known| known.id == commit.id);
                    commit.authored_ms = known.map(|known| known.authored_ms);
                }
            });
        }
    }

    fn set(&self, change: impl FnOnce(&mut Now)) {
        let Some(mut now) = self.now.try_get_untracked() else {
            return;
        };
        change(&mut now);
        if self.now.with_untracked(|was| *was != now) {
            self.now.set(now);
        }
    }
}

/// Changed files and the latest commits of a project, with room for so many files. A file
/// opens where it is.
#[component]
pub fn Brief(work: Work, #[prop(into)] room: Signal<usize>) -> impl IntoView {
    let start = work.start;
    let news = work.area.news;
    let project = Memo::new(move |_| work.place.project.get());
    Effect::new(move |_| {
        news.track();
        if let Some(project) = project.get() {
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
                    <h3>{what} " " <code>{branch}</code></h3>
                })
            }
            _ => None,
        })
    };
    let said = move || {
        let (said, is_late) = start.now.with(|now| match &now.known {
            Known::Repository(_) => None,
            Known::Asking => Some(("Looking at what changed".to_owned(), true)),
            Known::Folder => Some(("This folder has no Git repository.".to_owned(), false)),
            Known::Trouble(message) => Some((message.clone(), false)),
        })?;
        Some(view! { <p class:w-work-late=is_late>{said}</p> })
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
            {said}
            <For each=shown key=|change| format!("{change:?}") let:change>
                <Changed work change />
            </For>
            <Show when=move || { left() > 0 }>
                <button class="link w-work-more" on:click=move |_| all.set(true)>
                    {move || format!("{} more", left())}
                </button>
            </Show>
            <Show when=move || commits.with(|commits| !commits.is_empty())>
                <h3>"Latest commits"</h3>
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
