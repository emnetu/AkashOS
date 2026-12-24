//! The earlier versions of a project, and what going back to one would change.
//!
//! The service works out what would change, and saves what is there now before it does. That
//! takes a while in a large project, so it's asked about one version at a time, and only
//! about one where someone stays.

use std::{collections::HashMap, time::Duration};

use akash_proto::{
    Checkpoint, CheckpointId, CheckpointTrouble, CheckpointWork, Covers, KeepCheckpoint, NotSaved,
    PreviewRestore, ProjectId, ProjectRef, RestorePreview, RestoreScope,
};
use leptos::{leptos_dom::helpers::TimeoutHandle, prelude::*, task::spawn_local};
use serde::{Serialize, de::DeserializeOwned};

use super::{NO_VERSIONS, effect, sample_or_loading_now};
use crate::{
    canvas::cards::format::Clock,
    live::{self, Refused},
    world::state::{Place, World},
};

const LIST: &str = "/api/live/checkpoints";
const PREVIEW: &str = "/api/live/checkpoints/preview";
const KEEP: &str = "/api/live/checkpoints/keep";
/// At a version that stays.
pub const KEPT: &str = "Kept";
/// Whoever is at a line this long wants to know what going back there would change.
const PAUSE: Duration = Duration::from_millis(150);

/// Whether what a line shows, or its day by any other name, has all of the words.
fn fits(version: &Checkpoint, words: &str, clock: &Clock) -> bool {
    let at = version.at_ms;
    let (date, month) = clock.date(at);
    let line = [
        version.note.as_str(),
        &effect::moment(clock, at),
        if version.by_hand { KEPT } else { "" },
        clock.named(at),
        clock.weekday(at),
        &format!("{date} {month}"),
    ];
    let line = line.join(" ").to_lowercase();
    let words = words.to_lowercase();
    words.split_whitespace().all(|word| line.contains(word))
}

/// Looking saves what is there now, if files have changed. Those would push the others away
/// under someone's eyes, and in a project that always changes, each would lead to the next.
fn is_shown(version: &Checkpoint) -> bool {
    matches!(version.covers, Covers::Project { .. }) && !version.by_look
}

/// What going back to a version would change, or a sentence about why nobody can say.
pub type Compared = Result<RestorePreview, String>;

#[derive(Clone, Copy)]
pub struct Versions {
    world: World,
    day: StoredValue<u32>,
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
    asked: StoredValue<u32>,
    /// Rises when nothing that was worked out before holds any more.
    round: StoredValue<u32>,
    /// Rises when files may have changed since the last look.
    news: StoredValue<u32>,
    /// What was worked out is being looked at once more.
    pub is_old: RwSignal<bool>,
    timer: StoredValue<Option<TimeoutHandle>>,
    is_busy: StoredValue<bool>,
    /// The list has to be asked for again after that.
    is_stale: StoredValue<bool>,
    /// They open once there is an answer, or without one when this rings.
    pub coming: StoredValue<Option<TimeoutHandle>>,
}

impl Versions {
    pub fn of(world: World) -> Self {
        world.lasting(|| {
            use_context().unwrap_or_else(|| {
                let versions = Self {
                    world,
                    day: StoredValue::new(0),
                    place: RwSignal::new(None),
                    all: RwSignal::new(None),
                    trouble: RwSignal::new(None),
                    at: RwSignal::new(None),
                    compared: RwSignal::default(),
                    works: RwSignal::default(),
                    unsaved: RwSignal::default(),
                    asked: StoredValue::new(0),
                    round: StoredValue::new(0),
                    news: StoredValue::new(0),
                    is_old: RwSignal::new(false),
                    timer: StoredValue::new(None),
                    is_busy: StoredValue::new(false),
                    is_stale: StoredValue::new(false),
                    coming: StoredValue::new(None),
                };
                provide_context(versions);
                versions
            })
        })
    }

    /// Retire the old list, including a preview or a page still waiting to open.
    pub fn leave_day(self) {
        self.day.update_value(|day| *day = day.wrapping_add(1));
        self.stop();
        if let Some(timer) = self.coming.try_update_value(Option::take).flatten() {
            timer.clear();
        }
        self.begin(None, None);
        self.works.set(Vec::new());
        self.unsaved.set(Vec::new());
    }

    /// A save that was waiting on a list must not resume after a trip through the sample.
    pub fn same_day(self) -> impl Fn() -> bool + Copy {
        let day = self.day.get_value();
        move || self.day.get_value() == day && !sample_or_loading_now(self.world)
    }

    /// Someone comes to see the versions of a project, or everything again with `None`.
    pub fn begin(self, place: Option<Place>, at: Option<CheckpointId>) {
        let is_other = |before: &Option<Place>| before.map(|p| p.key) != place.map(|p| p.key);
        if self.place.with_untracked(is_other) {
            self.all.set(None);
            self.place.set(place);
        }
        // An answer that is still on its way may be about another project.
        self.asked.update_value(|asked| *asked += 1);
        self.forget();
        self.trouble.set(None);
        self.at.set(at);
    }

    pub fn project(self) -> Option<ProjectId> {
        if super::sample_or_loading(self.world) {
            return None;
        }
        self.place.get()?.project.get()
    }

    /// Recheck at the point of use. A delayed preview or a second request after
    /// listing the versions may run after the window switched to the sample day.
    pub async fn post<A: DeserializeOwned>(
        self,
        path: &str,
        body: &impl Serialize,
    ) -> Result<A, Refused> {
        if self.world.sample || sample_or_loading_now(self.world) {
            return Err(NO_VERSIONS.into());
        }
        live::post(path, body, None).await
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
        let mut all = self.post::<Vec<Checkpoint>>(LIST, &body).await?;
        all.retain(is_shown);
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

    /// Keeps a version until someone lets it go, or lets it go once room is needed.
    pub async fn stay(self, id: &CheckpointId, keep: bool) -> Result<(), Refused> {
        let Some(project_id) = untrack(|| self.project()) else {
            return Err("This version is no longer available.".into());
        };
        let wish = KeepCheckpoint {
            project_id,
            checkpoint: id.clone(),
            keep,
        };
        let same_day = self.same_day();
        let answer = self.post::<()>(KEEP, &wish).await;
        if !same_day() {
            return Ok(());
        }
        match &answer {
            // Its line says so by itself, and a new list would take the caret from there.
            Ok(()) => self.all.update_untracked(|all| {
                let mut all = all.iter_mut().flatten();
                if let Some(version) = all.find(|version| version.id == *id) {
                    version.by_hand = keep;
                }
            }),
            // It had to go, to make room.
            Err(refused) if refused.status == Some(404) => self.look().await,
            Err(_) => {}
        }
        answer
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

    /// Someone was elsewhere, where files may have changed. What was worked out stays until
    /// there is something newer: going back leaves alone what changed after it.
    pub fn compare_again(self) {
        let at = self.at.get_untracked();
        let is_known = self
            .compared
            .with_untracked(|compared| at.is_some_and(|at| compared.contains_key(&at)));
        if is_known {
            self.news.update_value(|news| *news += 1);
            self.is_old.set(true);
            self.compare();
        }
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
        self.is_old.set(false);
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
                let (round, _, question) = &next;
                let answer = self.post(PREVIEW, question).await;
                if self.round.get_value() == *round {
                    self.take(question.to.clone(), answer);
                }
                last = Some(next);
            }
            self.is_busy.set_value(false);
            self.is_old.set(false);
            if self.is_stale.get_value() {
                self.is_stale.set_value(false);
                self.look().await;
            }
        });
    }

    fn next(self) -> Option<(u32, u32, PreviewRestore)> {
        let question = PreviewRestore {
            project_id: untrack(|| self.project())?,
            to: self.at.get_untracked()?,
            scope: RestoreScope::Files,
        };
        Some((self.round.get_value(), self.news.get_value(), question))
    }

    fn take(self, to: CheckpointId, answer: Result<RestorePreview, Refused>) {
        // It had to go, to make room.
        if matches!(&answer, Err(refused) if refused.status == Some(404)) {
            self.is_stale.set_value(true);
        }
        self.compared.update(|compared| {
            if let Ok(now) = &answer {
                compared
                    .retain(|_, before| matches!(before, Ok(before) if before.seen == now.seen));
            }
            compared.insert(to, answer.map_err(|refused| refused.message));
        });
    }

    /// Those that fit the words, the newest first.
    pub fn narrowed(self, words: &str, clock: &Clock) -> Vec<Checkpoint> {
        self.all.with(|all| {
            let all = all.iter().flatten();
            all.filter(|version| fits(version, words, clock))
                .cloned()
                .collect()
        })
    }

    /// What isn't even in the newest one, so none of them brings it back.
    pub fn never_kept(self) -> Vec<NotSaved> {
        self.all.with(|all| {
            let newest = all.as_ref().and_then(|all| all.first());
            match newest.map(|version| &version.covers) {
                Some(Covers::Project { not_saved, .. }) => not_saved.clone(),
                _ => Vec::new(),
            }
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_found_by_its_time_its_day_and_what_it_was_kept_for() {
        const HOUR: i64 = 3_600_000;
        // Wednesday 23 December 2026, 14:00, an hour ahead of Greenwich.
        let clock = Clock {
            now_ms: 20_810 * 24 * HOUR + 13 * HOUR,
            offset_min: 60,
        };
        let version = |ago: i64| Checkpoint {
            id: CheckpointId("one".into()),
            at_ms: clock.now_ms - ago,
            note: "Before a terminal opened".into(),
            covers: Covers::Project {
                files: 3,
                bytes: 9,
                not_saved: Vec::new(),
                not_saved_count: 0,
            },
            by_hand: false,
            by_look: false,
            older_gone: false,
            interrupted: None,
        };
        let (morning, monday) = (version(5 * HOUR), version(48 * HOUR));
        for words in [
            "",
            "9:00",
            "at 9:00",
            "today",
            "Terminal open",
            "wednesday",
            "23 dec",
        ] {
            assert!(fits(&morning, words, &clock), "{words}");
        }
        for words in ["10:00", "yesterday", "terminal closed", "monday"] {
            assert!(!fits(&morning, words, &clock), "{words}");
        }
        for words in ["monday 14:00", "21 december", "monday terminal"] {
            assert!(fits(&monday, words, &clock), "{words}");
        }
        let kept = Checkpoint {
            by_hand: true,
            ..version(5 * HOUR)
        };
        assert!(fits(&kept, "kept today", &clock));
        assert!(!fits(&morning, "kept today", &clock));
    }
}
