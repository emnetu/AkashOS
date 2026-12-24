//! Every place the person has worked in, where it stands, and how it stands.
//!
//! Looking into a project can take a while, so asking about the world never waits long:
//! it answers with what is known and goes on looking.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use akash_live::Error;
use akash_proto::{
    ChangeKind, GrantedProject, Pace, Place, PlaceId, ProjectRef, Repository, Spot, Standing,
    Viewpoint, World, git_skipped,
};
use axum::http::StatusCode;
use futures_util::stream::{self, Stream};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::watch,
    time::{Instant, sleep, timeout},
};

use crate::{
    Services,
    reply::{Fault, Reply},
    runs::overlay,
    store::readable,
};

const PLACES: &str = "places";
const WORLD: &str = "world";
const VIEW: &str = "view";

/// How long the first look may take before the world is shown without it.
const PATIENCE: Duration = Duration::from_millis(250);
/// Several windows asking at once are one look.
const FRESH: Duration = Duration::from_secs(2);
/// How often a window that follows the world has it looked at.
const AGAIN: Duration = Duration::from_secs(4);
/// How soon a window hears that agents changed how a place stands.
const BREATH: Duration = Duration::from_millis(200);
/// Looking takes at most one part in this many of the time.
const SHARE: u32 = 10;
/// Far beyond any world, and far below where a number loses its precision.
const EDGE: f64 = 1e9;

/// What is kept about a place, also while its folder isn't granted.
#[derive(Serialize, Deserialize)]
struct Known {
    name: String,
    #[serde(default)]
    inside: Option<String>,
    spot: Option<Spot>,
}

/// How a place stands, and a number for everything that was read to say so.
#[derive(Clone, PartialEq)]
struct Seen {
    standing: Standing,
    read: u64,
}

pub struct Standings {
    seen: Mutex<HashMap<PlaceId, Seen>>,
    /// Counts up whenever something else was read in a place than before, also when the
    /// sentence about it stays the same: one commit follows another.
    changed: watch::Sender<u64>,
    /// Held during a look. When the next one makes sense.
    looking: tokio::sync::Mutex<Option<Instant>>,
}

impl Standings {
    pub fn new() -> Self {
        Self {
            seen: Mutex::default(),
            changed: watch::Sender::new(0),
            looking: Default::default(),
        }
    }

    fn seen(&self) -> MutexGuard<'_, HashMap<PlaceId, Seen>> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, place: PlaceId, now: Seen) {
        let before = self.seen().insert(place, now.clone());
        if before.as_ref() != Some(&now) {
            self.changed.send_modify(|count| *count += 1);
        }
    }
}

/// Looks at every granted project, one after the other: only one repository is read at a
/// time. Waits a moment for what isn't known yet, and never for news.
pub async fn look(services: &Arc<Services>) {
    let projects = services.live.catalog().projects;
    let known = {
        let seen = services.standings.seen();
        projects.iter().all(|p| seen.contains_key(&p.place))
    };
    let services = services.clone();
    let all = tokio::spawn(async move {
        let Ok(mut next) = services.standings.looking.try_lock() else {
            return;
        };
        let began = Instant::now();
        if next.is_some_and(|next| began < next) {
            return;
        }
        for project in projects {
            let seen = see(&services, &project).await;
            services.standings.set(project.place, seen);
        }
        *next = Some(Instant::now() + FRESH.max(began.elapsed() * SHARE));
    });
    if !known {
        let _ = timeout(PATIENCE, all).await;
    }
}

/// One item for every time the world should be read again, for as long as somebody listens.
pub fn follow(services: Arc<Services>) -> impl Stream<Item = ()> {
    stream::select(files(services.clone()), agents(services))
}

fn agents(services: Arc<Services>) -> impl Stream<Item = ()> {
    let changed = services.runs.changed();
    let seen = services.agents();
    let begin = (services, changed, seen);
    stream::unfold(begin, |(services, mut changed, seen)| async move {
        loop {
            changed.changed().await.ok()?;
            let now = services.agents();
            if now != seen {
                return Some(((), (services, changed, now)));
            }
            // An agent that speaks changes many times a second. How a place stands doesn't.
            sleep(BREATH).await;
        }
    })
}

fn files(services: Arc<Services>) -> impl Stream<Item = ()> {
    let mut changed = services.standings.changed.subscribe();
    changed.mark_changed();
    stream::unfold((services, changed), |(services, mut changed)| async move {
        loop {
            tokio::select! {
                told = changed.changed() => {
                    return told.ok().map(|()| ((), (services, changed)));
                }
                () = sleep(AGAIN) => look(&services).await,
            }
        }
    })
}

async fn see(services: &Services, project: &GrantedProject) -> Seen {
    let project_id = project.project_id.clone();
    let mut read = DefaultHasher::new();
    let (line, pace) = match services.live.repository(ProjectRef { project_id }).await {
        Ok(repository) => {
            serde_json::to_vec(&repository).ok().hash(&mut read);
            git(&repository)
        }
        // Without a repository there is nothing to report, and that is no fault.
        Err(Error::Missing) => (String::new(), Pace::Quiet),
        Err(Error::Busy) => match services.standings.seen().get(&project.place) {
            Some(known) => return known.clone(),
            None => (String::new(), Pace::Quiet),
        },
        Err(_) => (
            "AkashOS can't read this project's history.".into(),
            Pace::Quiet,
        ),
    };
    let standing = Standing {
        line,
        since_ms: None,
        pace,
        needs: Vec::new(),
    };
    Seen {
        standing,
        read: read.finish(),
    }
}

fn git(repository: &Repository) -> (String, Pace) {
    let (line, pace) = changes(repository);
    let line = match git_skipped(repository.skipped) {
        Some(note) if repository.changes.is_empty() && !repository.partial => format!("{note}."),
        Some(note) => format!("{line} {note}."),
        None => line,
    };
    (line, pace)
}

fn changes(repository: &Repository) -> (String, Pace) {
    let on = match &repository.branch {
        Some(branch) => format!(" on {branch}"),
        None => " on no branch".into(),
    };
    let conflicts = repository
        .changes
        .iter()
        .filter(|c| [c.staged, c.unstaged].contains(&Some(ChangeKind::Conflict)))
        .count();
    if conflicts > 0 {
        let line = match conflicts {
            1 => format!("One file has a conflict{on}."),
            n => format!("{n} files have conflicts{on}."),
        };
        return (line, Pace::Broken);
    }
    let incomplete = repository.partial || repository.skipped > 0;
    let line = match (repository.changes.len(), incomplete) {
        (0, false) => format!("Everything is committed{on}."),
        (0, true) => "Some files couldn't be compared.".into(),
        (1, false) => format!("One file changed{on}."),
        (n, false) => format!("{n} files changed{on}."),
        (1, true) => format!("At least one file changed{on}."),
        (n, true) => format!("At least {n} files changed{on}."),
    };
    (line, Pace::Quiet)
}

impl Services {
    pub fn agents(&self) -> Vec<Option<Standing>> {
        if let Some(day) = self.runs.day() {
            let places = day.world().places.into_iter();
            return places.map(|place| Some(place.standing)).collect();
        }
        let projects = self.live.catalog().projects.into_iter();
        let standing = |project: GrantedProject| self.runs.standing(&project.project_id);
        projects.map(standing).collect()
    }

    pub fn world(&self) -> Reply<World> {
        if let Some(day) = self.runs.day() {
            return Ok(day.world());
        }
        let _alone = self.alone();
        let mut known: HashMap<PlaceId, Known> = self
            .fs
            .records(PLACES)?
            .into_iter()
            .filter_map(|(id, bytes)| Some((PlaceId(id), readable(PLACES, &bytes)?)))
            .collect();
        let mut places = Vec::new();
        for project in self.live.catalog().projects {
            let kept = known.remove(&project.place);
            let place = Known {
                name: project.name,
                inside: self.live.inside(&project.project_id).map(Into::into),
                spot: kept.as_ref().and_then(|k| k.spot),
            };
            if kept.is_none_or(|k| (k.name, k.inside) != (place.name.clone(), place.inside.clone()))
            {
                self.keep(&project.place, &place)?;
            }
            let files = self.standings.seen().get(&project.place).cloned();
            let agents = self.runs.standing(&project.project_id);
            places.push(Place {
                standing: overlay(files.map_or_else(quiet, |s| s.standing), agents),
                id: project.place,
                project: Some(project.project_id),
                name: place.name,
                hint: place.inside,
                spot: place.spot,
            });
        }
        places.extend(known.into_iter().map(|(id, place)| Place {
            id,
            name: place.name,
            hint: place.inside,
            project: None,
            spot: place.spot,
            standing: Standing {
                line: "Its folder isn't open.".into(),
                ..quiet()
            },
        }));
        places.sort_by(|a, b| (&a.name, &a.hint, &a.id).cmp(&(&b.name, &b.hint, &b.id)));
        let mut named: HashMap<String, usize> = HashMap::new();
        for place in &places {
            *named.entry(place.name.clone()).or_default() += 1;
        }
        for place in &mut places {
            place.hint = place.hint.take().filter(|_| named[&place.name] > 1);
        }
        let view = self.fs.record(WORLD, VIEW)?;
        Ok(World {
            places,
            view: view.and_then(|bytes| readable(WORLD, &bytes)),
            sample: None,
        })
    }

    pub fn place_at(&self, id: &PlaceId, spot: Spot) -> Reply<()> {
        within([spot.x, spot.y])?;
        if let Some(day) = self.runs.day() {
            let placed = day.place_at(id, spot).then_some(());
            return placed.ok_or_else(Fault::missing);
        }
        let _alone = self.alone();
        let mut place: Known = self
            .fs
            .record(PLACES, &id.0)?
            .and_then(|bytes| readable(PLACES, &bytes))
            .ok_or_else(Fault::missing)?;
        place.spot = Some(spot);
        self.keep(id, &place)
    }

    /// Takes a place whose folder isn't open out of the world. Its files are untouched.
    pub fn forget_place(&self, id: &PlaceId) -> Reply<()> {
        let _alone = self.alone();
        let open = self.live.catalog().projects;
        // The day has no closed ones, and what is stored has nothing to do with it.
        if self.runs.day().is_some() || open.iter().any(|p| p.place == *id) {
            return Err(Fault::new(
                StatusCode::CONFLICT,
                "This project is open, so its place stays.",
            ));
        }
        match self.fs.remove_record(PLACES, &id.0)? {
            true => Ok(()),
            false => Err(Fault::missing()),
        }
    }

    pub fn look_from(&self, view: Viewpoint) -> Reply<()> {
        within([view.x, view.y])?;
        if !(1e-4..=1e3).contains(&view.zoom) {
            return Err(nowhere());
        }
        if let Some(day) = self.runs.day() {
            day.look_from(view);
            return Ok(());
        }
        let bytes = serde_json::to_vec(&view).map_err(akash_fs::FsError::from)?;
        Ok(self.fs.set_record(WORLD, VIEW, &bytes)?)
    }

    fn keep(&self, id: &PlaceId, place: &Known) -> Reply<()> {
        let bytes = serde_json::to_vec(place).map_err(akash_fs::FsError::from)?;
        Ok(self.fs.set_record(PLACES, &id.0, &bytes)?)
    }
}

fn quiet() -> Standing {
    Standing {
        line: String::new(),
        since_ms: None,
        pace: Pace::Quiet,
        needs: Vec::new(),
    }
}

fn within(numbers: [f64; 2]) -> Reply<()> {
    if numbers.iter().all(|n| n.abs() <= EDGE) {
        return Ok(());
    }
    Err(nowhere())
}

fn nowhere() -> Fault {
    Fault::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "That is outside the world.",
    )
}

#[cfg(test)]
mod tests {
    use akash_proto::Change;

    use super::*;

    #[test]
    fn a_place_never_claims_more_than_was_compared() {
        let change = |unstaged| Change {
            path: "a".into(),
            staged: None,
            unstaged: Some(unstaged),
        };
        let line = |changes: Vec<Change>, partial, skipped| {
            git(&Repository {
                branch: Some("main".into()),
                changes,
                commits: Vec::new(),
                partial,
                skipped,
            })
        };
        let modified = || change(ChangeKind::Modified);
        for (changes, partial, expected) in [
            (vec![], false, "Everything is committed on main."),
            (vec![], true, "Some files couldn't be compared."),
            (vec![modified()], false, "One file changed on main."),
            (vec![modified()], true, "At least one file changed on main."),
        ] {
            assert_eq!(line(changes, partial, 0), (expected.into(), Pace::Quiet));
        }
        assert_eq!(
            line(vec![modified(), change(ChangeKind::Conflict)], true, 0),
            ("One file has a conflict on main.".into(), Pace::Broken)
        );
        assert_eq!(
            line(vec![], false, 1).0,
            "Git was told to leave out 1 file."
        );
        assert_eq!(
            line(vec![modified()], false, 2).0,
            "At least one file changed on main. Git was told to leave out 2 files."
        );
        assert_eq!(
            line(vec![], true, 1).0,
            "Some files couldn't be compared. Git was told to leave out 1 file."
        );
    }
}
