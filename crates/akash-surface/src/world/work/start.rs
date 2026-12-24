//! What a project shows while no file is open in it: what changed, and the latest commits.

use std::collections::VecDeque;

use akash_proto::{
    Change, ChangeKind, HistoryPage, ProjectHistory, ProjectId, ProjectRef, Repository, git_skipped,
};
use leptos::{prelude::*, task::spawn_local};

use super::{find::FILE, service, state::Work};
use crate::{
    canvas::cards::format::Clock,
    world::icon::{Icon, Sign},
};

/// As many files as one takes in at a glance, and as many commits as tell what was done last,
/// however much room there is.
const FILES: usize = 8;
const COMMITS: usize = 8;
/// What happens within this time leads to one more look, not to many.
const GATHER_MS: i32 = 400;

/// The project as the service last told it. It stays while other things show, so the view
/// is there at once when someone comes back to it.
#[derive(Clone, Copy)]
pub struct Start {
    now: RwSignal<Now>,
    day: RwSignal<Option<akash_proto::SampleDay>>,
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

/// Projects that are still to be looked at. The service looks into one repository at a
/// time, so a window that shows several asks for them in turn. One that changes while it is
/// looked at gets another turn.
#[derive(Clone, Copy)]
pub struct Turns {
    waiting: StoredValue<VecDeque<(ProjectId, Start)>>,
    goes_on: StoredValue<bool>,
}

impl Turns {
    pub fn new() -> Self {
        Self {
            waiting: StoredValue::new(VecDeque::new()),
            goes_on: StoredValue::new(false),
        }
    }

    /// A look at a large project can take seconds, so the one that is known to have changed,
    /// or that someone is in, comes `first`.
    fn add(&self, project: ProjectId, start: Start, first: bool) {
        self.waiting.update_value(|waiting| {
            if first {
                waiting.retain(|(other, _)| *other != project);
                waiting.push_front((project, start));
            } else if waiting.iter().all(|(other, _)| *other != project) {
                waiting.push_back((project, start));
            }
        });
        let goes_on = |on: &mut bool| std::mem::replace(on, true);
        if self.goes_on.try_update_value(goes_on) != Some(false) {
            return;
        }
        let turns = *self;
        spawn_local(async move {
            // All that ask at the same moment, so that the first is among them.
            service::wait(0).await;
            let next = |waiting: &mut VecDeque<_>| waiting.pop_front();
            while let Some((project, start)) = turns.waiting.try_update_value(next).flatten() {
                start.read(project.clone()).await;
                let is_next = |waiting: &VecDeque<(ProjectId, Start)>| {
                    waiting.front().is_some_and(|(next, _)| *next == project)
                };
                if turns.waiting.try_with_value(is_next) == Some(true) {
                    service::wait(GATHER_MS).await;
                }
            }
            turns.goes_on.try_set_value(false);
        });
    }
}

impl Work {
    /// Something in this project is different, and it may be another file.
    pub fn look_again(&self) {
        if let Some(project) = self.project() {
            self.area.turns.add(project, self.start, true);
        }
    }
}

impl Start {
    pub fn new(day: RwSignal<Option<akash_proto::SampleDay>>) -> Self {
        Self {
            now: RwSignal::new(Now::default()),
            day,
        }
    }

    /// Whether there is anything to compare a file with. Nobody may have looked yet.
    pub fn has_commits(&self) -> bool {
        self.now
            .with(|now| !matches!(now.known, Known::Folder | Known::Trouble(_)))
    }

    /// Whether what changed is known, or about to be.
    pub fn tells(&self) -> bool {
        self.now
            .with(|now| matches!(now.known, Known::Asking | Known::Repository(_)))
    }

    async fn read(self, project_id: ProjectId) {
        let project = ProjectRef {
            project_id: project_id.clone(),
        };
        let repository = loop {
            // A refresh can change the world while this project waits its turn.
            if self.day.get_untracked().is_some() {
                return;
            }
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
        if self.day.get_untracked().is_some()
            || self.now.try_with_untracked(is_dated) != Some(false)
        {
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

/// Changed files and the latest commits of a project, with room for so many files and half as
/// many commits. Where fewer files changed there are more commits. In a window with this
/// project `alone`, the way to all its files stands here too. As a `part` of the work it has
/// that name, and may have the focus.
#[component]
pub fn Brief(
    work: Work,
    #[prop(into)] room: Signal<usize>,
    #[prop(optional, into)] alone: Signal<bool>,
    #[prop(optional)] part: Option<&'static str>,
) -> impl IntoView {
    let start = work.start;
    let news = work.area.news;
    let project = Memo::new(move |_| {
        work.place
            .project
            .get()
            .filter(|_| work.area.world.sample_day.get().is_none())
    });
    Effect::new(move |_| {
        news.track();
        if let Some(project) = project.get() {
            let is_here = work.area.world.here() == Some(work.place);
            work.area.turns.add(project, start, is_here);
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
        let most = room.get().min(FILES);
        if !all.get() && changes.len() > most {
            changes.truncate(most.saturating_sub(1).max(1));
        }
        changes
    };
    let left = move || changes.with(Vec::len) - shown().len();
    let head = move || {
        start.now.with(|now| match &now.known {
            Known::Repository(repository) => {
                let branch = repository.branch.as_deref().unwrap_or("no branch");
                // The open project's sentence can instead be about an agent.
                let already_said = || {
                    part.is_some()
                        && work.place.standing.with(|standing| {
                            standing.line == format!("Everything is committed on {branch}.")
                        })
                };
                let what = match (repository.changes.is_empty(), repository.partial) {
                    (false, _) => "Changed".to_owned(),
                    (true, false) if repository.skipped == 0 && already_said() => return None,
                    (true, false) => git_skipped(repository.skipped)
                        .unwrap_or_else(|| "All committed".to_owned()),
                    (true, true) => "Some files couldn't be compared".to_owned(),
                };
                Some(view! { <h3><Sign icon=Icon::Pull /> {what} " on " <code>{branch.to_owned()}</code></h3> })
            }
            _ => None,
        })
    };
    let is_repository = Memo::new(move |_| {
        start
            .now
            .with(|now| matches!(now.known, Known::Repository(_)))
    });
    let said = move || {
        let (said, is_late) = start.now.with(|now| match &now.known {
            Known::Repository(repository)
                if repository.partial || !repository.changes.is_empty() =>
            {
                git_skipped(repository.skipped).map(|note| (format!("{note}."), false))
            }
            Known::Repository(_) => None,
            Known::Asking => Some(("Looking at what changed".to_owned(), true)),
            // Among others, a project with nothing to say only has its name.
            Known::Folder if part.is_none() && !alone.get() => None,
            Known::Folder => Some(("This folder has no Git repository.".to_owned(), false)),
            Known::Trouble(message) => Some((message.clone(), false)),
        })?;
        Some(view! { <p class:w-work-late=is_late>{said}</p> })
    };
    let commits = Memo::new(move |_| {
        let room = room.get();
        let files = changes.with(Vec::len).min(room).min(FILES);
        let some = room - files + (room / 2).max(1);
        start
            .now
            .with(|now| now.commits.iter().take(some).cloned().collect::<Vec<_>>())
    });
    let latest = move || match commits.with(Vec::len) {
        1 => "Latest commit",
        _ => "Latest commits",
    };
    let time = move |ms: i64| {
        let clock = Clock {
            now_ms: shell.now_ms.get(),
            offset_min: shell.offset_min,
        };
        clock.listed(ms)
    };
    view! {
        <section class="w-work-brief" aria-label="What changed" data-field=part tabindex=part.map(|_| "-1")>
            <div class="w-work-head">
                {head}
                <Show when=move || alone.get() && is_repository.get()>
                    <button class="link" on:click=move |_| work.ask(FILE)>
                        "All files " <kbd>"Ctrl P"</kbd>
                    </button>
                </Show>
            </div>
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
                <h3>{latest}</h3>
                <ul>
                    <For each=move || commits.get() key=|one| one.id.clone() let:commit>
                        <li>
                            <code class="w-commit-id">{commit.id.chars().take(7).collect::<String>()}</code>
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
    let field = format!("row-{path}");
    let compare = {
        let path = path.clone();
        move |_| work.compare(Some(path.clone()))
    };
    view! {
        <button class="w-work-change" data-field=field data-first on:click=compare>
            <Sign icon=Icon::File />
            <code class="link">{path}</code>
            {note}
        </button>
    }
}
