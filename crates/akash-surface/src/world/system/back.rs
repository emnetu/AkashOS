//! Going back to an earlier version of a project, and from there to how it was before.
//!
//! The service saves what is there now before it changes anything. So going back is undone
//! by going to the version from right before it.

use std::time::Duration;

use akash_proto::{
    Checkpoint, CheckpointId, Deed, ProjectId, ProjectRef, RestoreProject, RestoreScope, Restored,
};
use leptos::{prelude::*, task::spawn_local};

use super::{effect, versions::Versions};
use crate::{
    canvas::cards::format::Clock,
    live::Refused,
    world::{agents, deeds::Said, state::World},
};

const RESTORE: &str = "/api/live/checkpoints/restore";
const SAVE: &str = "/api/live/checkpoints/save";
const DISMISS: &str = "/api/live/checkpoints/dismiss";
/// What takes longer than this is said while it goes on.
const LONG: Duration = Duration::from_millis(400);
/// How many can be undone, one after the other.
const MOST: usize = 50;

/// A project went back to `to`. Right before, it was like `from`.
#[derive(Debug, Clone, PartialEq)]
struct Went {
    from: CheckpointId,
    to: CheckpointId,
    scope: RestoreScope,
    /// From when the version is that it went to.
    to_ms: i64,
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    /// To a version that someone chose.
    Back,
    /// The files are back already, and now the commits as well.
    Commits,
    Undo(Went),
}

#[derive(Clone, Copy)]
pub struct Back {
    /// The version that a project goes to right now.
    pub to: RwSignal<Option<CheckpointId>>,
    /// The latest last.
    went: StoredValue<Vec<Went>>,
}

impl Back {
    pub fn of(world: World) -> Self {
        world.lasting(|| {
            use_context().unwrap_or_else(|| {
                let back = Self {
                    to: RwSignal::new(None),
                    went: StoredValue::default(),
                };
                provide_context(back);
                back
            })
        })
    }

    pub fn is_going(self) -> bool {
        self.to.with_untracked(Option::is_some)
    }

    /// Goes to a version, and says what is so now.
    pub fn go(self, world: World, wish: RestoreProject) {
        // Pressed twice, it would be done twice.
        if self.is_going() {
            return;
        }
        self.to.set(Some(wish.to.clone()));
        world.said.set(None);
        let versions = Versions::of(world);
        let same_day = versions.same_day();
        let name = called(world, &wish.project_id);
        // Whoever sees the versions sees it there.
        let is_seen = untrack(|| versions.project()).as_ref() == Some(&wish.project_id);
        let text = format!("Putting {name} back…");
        let going = move || {
            if !same_day() {
                return;
            }
            world.said.set(Some(Said {
                text,
                ..Said::default()
            }));
        };
        let going = (!is_seen).then(|| set_timeout_with_handle(going, LONG));
        spawn_local(async move {
            let answer = versions.post::<Restored>(RESTORE, &wish).await;
            if !same_day() {
                return self.to.set(None);
            }
            let had_commits = versions.had_commits(&wish.to);
            versions.forget();
            versions.look().await;
            if !same_day() {
                return self.to.set(None);
            }
            let said = match answer {
                Ok(restored) => {
                    let before = if restored.files > 0 {
                        Some(versions.time_of(&wish.project_id, &restored.undo).await)
                    } else {
                        None
                    };
                    if !same_day() {
                        return self.to.set(None);
                    }
                    let kind = self.went.with_value(|went| kind(went, &wish));
                    let to_ms = match &kind {
                        Kind::Undo(went) => went.to_ms,
                        _ => versions.time_of(&wish.project_id, &wish.to).await,
                    };
                    if !same_day() {
                        return self.to.set(None);
                    }
                    let did = Did {
                        kind,
                        wish,
                        restored,
                        to_ms,
                        had_commits,
                    };
                    self.went.update_value(|went| did.remember(went));
                    let clock = clock(world);
                    let said = did.told(&name, &clock);
                    if let Some(before) = before {
                        let how = way_back(&name, &clock, before);
                        match said.undo.clone() {
                            Some(undo) => agents::undo_on_the_line(world, undo, how),
                            None => agents::undo_elsewhere(world, how),
                        }
                    }
                    said
                }
                Err(refused) => failed(refused, wish),
            };
            if let Some(Ok(going)) = going {
                going.clear();
            }
            self.to.set(None);
            world.said.set(Some(said));
            versions.compare();
        });
    }

    /// Keeps a version of what is there now, because someone wants one.
    pub fn keep(self, world: World, project: ProjectId) {
        let versions = Versions::of(world);
        let same_day = versions.same_day();
        let name = called(world, &project);
        spawn_local(async move {
            let body = ProjectRef {
                project_id: project.clone(),
            };
            let before = versions.list(&project).await.unwrap_or_default();
            if !same_day() {
                return;
            }
            let saved = versions.post::<Checkpoint>(SAVE, &body).await;
            if !same_day() {
                return;
            }
            if let Ok(saved) = &saved
                && !was_there(saved, &before)
            {
                agents::undo_elsewhere(world, by_hand(&name, &clock(world), saved.at_ms, true));
            }
            versions.forget();
            versions.look().await;
            if !same_day() {
                return;
            }
            world.said.set(Some(match saved {
                Ok(saved) => kept(&name, &saved, &before, &clock(world)),
                Err(refused) => again(refused.message, Deed::KeepVersion { project }),
            }));
            versions.compare();
        });
    }

    /// Going back stopped halfway, and someone goes on from there.
    pub fn leave(self, world: World, project: ProjectId) {
        let versions = Versions::of(world);
        let same_day = versions.same_day();
        spawn_local(async move {
            let body = ProjectRef {
                project_id: project,
            };
            let answer = versions.post::<()>(DISMISS, &body).await;
            if !same_day() {
                return;
            }
            if let Err(refused) = answer {
                return world.trouble(refused.message);
            }
            agents::undo_elsewhere(
                world,
                "Open the earlier versions to choose another version.",
            );
            versions.look().await;
        });
    }
}

/// The window keeps in mind what went back, so "Undo" can say what it undid.
fn kind(went: &[Went], wish: &RestoreProject) -> Kind {
    let Some(last) = went.last() else {
        return Kind::Back;
    };
    let is_same = wish.scope == last.scope;
    if is_same && wish.to == last.from && wish.seen == last.to {
        return Kind::Undo(last.clone());
    }
    let has_files = last.scope == RestoreScope::Files && wish.scope != RestoreScope::Files;
    match has_files && wish.to == last.to && wish.seen == last.from {
        true => Kind::Commits,
        false => Kind::Back,
    }
}

struct Did {
    kind: Kind,
    wish: RestoreProject,
    restored: Restored,
    to_ms: i64,
    /// There were commits between the two.
    had_commits: bool,
}

impl Did {
    fn remember(&self, went: &mut Vec<Went>) {
        if self.restored.files == 0 {
            return;
        }
        if let Kind::Undo(_) = self.kind {
            went.pop();
            return;
        }
        went.push(Went {
            from: self.restored.undo.clone(),
            to: self.wish.to.clone(),
            scope: self.wish.scope.clone(),
            to_ms: self.to_ms,
        });
        let more = went.len().saturating_sub(MOST);
        went.drain(..more);
    }

    fn told(self, name: &str, clock: &Clock) -> Said {
        let moment = effect::moment(clock, self.to_ms);
        let done = match (&self.kind, &self.wish.scope) {
            (Kind::Commits, _) => format!("{name} is as it was {moment}, commits included"),
            (Kind::Undo(_), RestoreScope::FilesAndHistory) => "The commits are back".into(),
            (Kind::Undo(_), _) => {
                format!(
                    "Going back to {} is undone",
                    effect::time(clock, self.to_ms)
                )
            }
            (Kind::Back, _) => format!("{name} is as it was {moment}"),
        };
        let go = |to: &CheckpointId, seen: &CheckpointId, scope: &RestoreScope| Deed::GoBack {
            project: self.wish.project_id.clone(),
            to: to.clone(),
            scope: scope.clone(),
            seen: seen.clone(),
        };
        let (
            Restored { undo, files, .. },
            RestoreProject {
                to, scope, seen, ..
            },
        ) = (&self.restored, &self.wish);
        let (text, wrong) = effect::after(&self.restored, &done);
        if wrong {
            // What somebody changed meanwhile was saved now, so there is a way back to it.
            return again(text, go(to, undo, scope));
        }
        if *files == 0 {
            return Said {
                text,
                ..Said::default()
            };
        }
        if let Kind::Undo(_) = self.kind {
            return Said {
                text,
                more: vec![("Bring it back".into(), go(seen, to, scope))],
                ..Said::default()
            };
        }
        // What stayed as it is would go back with the commits, without a word about it.
        let has_all = self.restored.skipped_count == 0 && *scope == RestoreScope::Files;
        let commits = (self.had_commits && has_all).then(|| {
            let deed = go(to, undo, &RestoreScope::FilesAndHistory);
            ("Take the commits back too".to_owned(), deed)
        });
        Said {
            text,
            more: commits.into_iter().collect(),
            undo: Some(go(undo, to, scope)),
            ..Said::default()
        }
    }
}

fn way_back(name: &str, clock: &Clock, before: i64) -> String {
    if before == 0 {
        return format!("Open the earlier versions of {name} to choose a version.");
    }
    let time = effect::time(clock, before);
    format!("Open the earlier versions of {name} and press Put {name} back to {time}.")
}

pub fn by_hand(name: &str, clock: &Clock, at_ms: i64, keep: bool) -> String {
    let time = effect::time(clock, at_ms);
    match keep {
        true => format!("Open the earlier versions of {name} and let the one from {time} go."),
        false => format!("Open the earlier versions of {name} and keep the one from {time}."),
    }
}

fn was_there(saved: &Checkpoint, before: &[Checkpoint]) -> bool {
    before.iter().any(|version| version.id == saved.id)
}

/// `before` are the versions that someone could see until now.
fn kept(name: &str, saved: &Checkpoint, before: &[Checkpoint], clock: &Clock) -> Said {
    let text = match was_there(saved, before) {
        true => {
            let time = effect::time(clock, saved.at_ms);
            format!("{name} hasn't changed since {time}.")
        }
        false => format!("You kept {name} as it is."),
    };
    Said {
        text,
        ..Said::default()
    }
}

fn failed(refused: Refused, wish: RestoreProject) -> Said {
    if refused.status == Some(404) {
        // A version that is gone doesn't come back.
        return Said {
            text: refused.message,
            wrong: true,
            ..Said::default()
        };
    }
    let deed = Deed::GoBack {
        project: wish.project_id,
        to: wish.to,
        scope: wish.scope,
        seen: wish.seen,
    };
    again(refused.message, deed)
}

fn again(text: String, deed: Deed) -> Said {
    Said {
        text,
        more: vec![("Try again".into(), deed)],
        wrong: true,
        ..Said::default()
    }
}

fn called(world: World, project: &ProjectId) -> String {
    let place = world.place_of(project);
    place.map_or_else(|| "The project".into(), |place| untrack(|| place.called()))
}

fn clock(world: World) -> Clock {
    Clock {
        now_ms: world.shell.now_ms.get_untracked(),
        offset_min: world.shell.offset_min,
    }
}

#[cfg(test)]
mod tests;
