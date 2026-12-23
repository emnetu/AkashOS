//! The earlier versions of a project, and what going back to one would change.
//!
//! The service works out what would change, and saves what is there now before it does. That
//! takes a while in a large project, so it's asked about one version at a time, and only
//! about one where someone stays.

use std::{collections::HashMap, time::Duration};

use akash_proto::{
    Checkpoint, CheckpointId, CheckpointTrouble, CheckpointWork, Covers, PreviewRestore, ProjectId,
    ProjectRef, RestorePreview, RestoreScope,
};
use leptos::{leptos_dom::helpers::TimeoutHandle, prelude::*, task::spawn_local};

use crate::{
    live::{self, Refused},
    world::state::{Place, World},
};

const LIST: &str = "/api/live/checkpoints";
const PREVIEW: &str = "/api/live/checkpoints/preview";
/// Whoever is at a line this long wants to know what going back there would change.
const PAUSE: Duration = Duration::from_millis(150);

/// What going back to a version would change, or a sentence about why nobody can say.
pub type Compared = Result<RestorePreview, String>;

#[derive(Clone, Copy)]
pub struct Versions {
    /// The project they are of.
    pub place: RwSignal<Option<Place>>,
    /// The newest first. `None` until the first answer.
    pub all: RwSignal<Option<Vec<Checkpoint>>>,
    /// Why the last question about them has no answer.
    pub trouble: RwSignal<Option<String>>,
    /// The one someone is at.
    pub at: RwSignal<Option<CheckpointId>>,
    /// For those someone has been at. All of it compares with the same moment.
    pub compared: RwSignal<HashMap<CheckpointId, Compared>>,
    works: RwSignal<Vec<CheckpointWork>>,
    unsaved: RwSignal<Vec<CheckpointTrouble>>,
    /// Looking saved this one. It's what is there now, so it isn't an earlier version yet.
    now: StoredValue<Option<CheckpointId>>,
    asked: StoredValue<u32>,
    /// Rises when nothing that was worked out before holds any more.
    round: StoredValue<u32>,
    timer: StoredValue<Option<TimeoutHandle>>,
    is_busy: StoredValue<bool>,
    /// The list has to be asked for again after that.
    is_stale: StoredValue<bool>,
}

impl Versions {
    pub fn of(world: World) -> Self {
        world.lasting(|| {
            use_context().unwrap_or_else(|| {
                let versions = Self {
                    place: RwSignal::new(None),
                    all: RwSignal::new(None),
                    trouble: RwSignal::new(None),
                    at: RwSignal::new(None),
                    compared: RwSignal::default(),
                    works: RwSignal::default(),
                    unsaved: RwSignal::default(),
                    now: StoredValue::new(None),
                    asked: StoredValue::new(0),
                    round: StoredValue::new(0),
                    timer: StoredValue::new(None),
                    is_busy: StoredValue::new(false),
                    is_stale: StoredValue::new(false),
                };
                provide_context(versions);
                versions
            })
        })
    }

    /// Someone comes to see the versions of a project, or everything again with `None`.
    pub fn begin(self, place: Option<Place>, at: Option<CheckpointId>) {
        let is_other = |before: &Option<Place>| before.map(|p| p.key) != place.map(|p| p.key);
        if self.place.with_untracked(is_other) {
            self.all.set(None);
            self.place.set(place);
        }
        self.forget();
        self.trouble.set(None);
        self.at.set(at);
    }

    pub fn project(self) -> Option<ProjectId> {
        self.place.get()?.project.get()
    }

    /// Asks which there are.
    pub async fn look(self) {
        let Some(project_id) = untrack(|| self.project()) else {
            return;
        };
        let turn = self.asked.get_value() + 1;
        self.asked.set_value(turn);
        let answer = self.list(&project_id).await;
        if self.asked.get_value() != turn {
            return;
        }
        let all = match answer {
            Ok(all) => all,
            Err(refused) => return self.trouble.set(Some(refused.message)),
        };
        let at = self.at.get_untracked();
        let at = at.filter(|at| all.iter().any(|version| version.id == *at));
        let at = at.or_else(|| all.first().map(|version| version.id.clone()));
        self.trouble.set(None);
        self.all.set(Some(all));
        if self.at.get_untracked() != at {
            self.at.set(at);
        }
    }

    /// The whole versions of a project that someone can go back to, the newest first.
    pub async fn list(self, project: &ProjectId) -> Result<Vec<Checkpoint>, Refused> {
        let body = ProjectRef {
            project_id: project.clone(),
        };
        let mut all = live::post::<Vec<Checkpoint>>(LIST, &body, None).await?;
        let now = self.now.get_value();
        all.retain(|version| {
            matches!(version.covers, Covers::Project { .. }) && Some(&version.id) != now.as_ref()
        });
        Ok(all)
    }

    /// From when a version is, also when nobody sees the versions of its project.
    pub async fn time_of(self, project: &ProjectId, id: &CheckpointId) -> i64 {
        let find = |all: &[Checkpoint]| {
            let mut all = all.iter();
            all.find(|version| version.id == *id).map(|it| it.at_ms)
        };
        let shown = |all: &Option<Vec<Checkpoint>>| find(all.as_deref().unwrap_or_default());
        match self.all.with_untracked(shown) {
            Some(at_ms) => at_ms,
            None => {
                let all = self.list(project).await.unwrap_or_default();
                find(&all).unwrap_or_default()
            }
        }
    }

    /// Whether there were commits since that version, as far as someone looked.
    pub fn had_commits(self, id: &CheckpointId) -> bool {
        self.compared.with_untracked(|compared| {
            let compared = compared.get(id).and_then(|compared| compared.as_ref().ok());
            compared.is_some_and(|compared| compared.history_changed)
        })
    }

    /// Finds out what going back to the version someone is at would change, once they stay.
    pub fn compare(self) {
        self.stop();
        let timer = set_timeout_with_handle(move || self.work_out(), PAUSE);
        self.timer.set_value(timer.ok());
    }

    /// Nobody wants to know any more.
    pub fn stop(self) {
        if let Some(timer) = self.timer.try_update_value(Option::take).flatten() {
            timer.clear();
        }
    }

    /// The files are others now, so all of it has to be worked out again.
    pub fn forget(self) {
        self.round.update_value(|round| *round += 1);
        self.now.set_value(None);
        self.compared.update(HashMap::clear);
    }

    fn work_out(self) {
        if self.is_busy.get_value() {
            return;
        }
        self.is_busy.set_value(true);
        spawn_local(async move {
            let mut last = None;
            while let Some(next) = self.next().filter(|next| last.as_ref() != Some(next)) {
                let (round, question) = &next;
                let answer = live::post(PREVIEW, question, None).await;
                if self.round.get_value() == *round {
                    self.take(question.to.clone(), answer);
                }
                last = Some(next);
            }
            self.is_busy.set_value(false);
            if self.is_stale.get_value() {
                self.is_stale.set_value(false);
                self.look().await;
            }
        });
    }

    fn next(self) -> Option<(u32, PreviewRestore)> {
        let question = PreviewRestore {
            project_id: untrack(|| self.project())?,
            to: self.at.get_untracked()?,
            scope: RestoreScope::Files,
        };
        Some((self.round.get_value(), question))
    }

    fn take(self, to: CheckpointId, answer: Result<RestorePreview, Refused>) {
        match &answer {
            Ok(now) => {
                let is_listed = self.all.with_untracked(|all| {
                    let mut all = all.iter().flatten();
                    all.any(|version| version.id == now.seen)
                });
                self.now.set_value((!is_listed).then(|| now.seen.clone()));
            }
            // It had to go, to make room.
            Err(refused) if refused.status == Some(404) => self.is_stale.set_value(true),
            Err(_) => {}
        }
        self.compared.update(|compared| {
            if let Ok(now) = &answer {
                compared
                    .retain(|_, before| matches!(before, Ok(before) if before.seen == now.seen));
            }
            compared.insert(to, answer.map_err(|refused| refused.message));
        });
    }

    /// What the service is saving or putting back, and what it couldn't save.
    pub fn hears(self, works: &[CheckpointWork], unsaved: &[CheckpointTrouble]) {
        let was_at_work = untrack(|| self.work()).is_some();
        self.works.set(works.to_vec());
        self.unsaved.set(unsaved.to_vec());
        // A version may have come. While something is worked out here, that's the one of now.
        if was_at_work && untrack(|| self.work()).is_none() {
            match self.is_busy.get_value() {
                true => self.is_stale.set_value(true),
                false => spawn_local(self.look()),
            }
        }
    }

    /// What the service is doing with this project right now.
    pub fn work(self) -> Option<CheckpointWork> {
        let project = self.project()?;
        self.works.with(|works| {
            let mut works = works.iter();
            works.find(|work| work.project_id == project).cloned()
        })
    }

    /// Why what changed lately has no way back.
    pub fn unsaved(self) -> Option<CheckpointTrouble> {
        let project = self.project()?;
        self.unsaved.with(|unsaved| {
            let mut unsaved = unsaved.iter();
            unsaved.find(|one| one.project_id == project).cloned()
        })
    }
}
