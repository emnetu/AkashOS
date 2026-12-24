//! The day as it goes on. All of it is in memory: there is no project folder, no copy and
//! nothing to save.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

use akash_kernel::SharedKernel;
use akash_proto::{
    Away, Pace, Place, PlaceId, ProjectId, SampleDay, Spot, Standing, Viewpoint, World,
};
use tokio::{
    sync::{Notify, watch},
    time::sleep,
};

use super::{
    clock::Clock,
    events::{Event, events},
    scene::Scene,
    story::Story,
    when::{MINUTE, Moment},
};

/// An invented day of someone who directs many agents. It answers in place of real runs.
pub struct Day(pub(super) Arc<Player>);

pub(super) struct Player {
    pub kernel: SharedKernel,
    now: Mutex<Now>,
    changed: watch::Sender<u64>,
    /// Something comes sooner than expected, or nobody is left who looks.
    woken: Arc<Notify>,
}

/// Where the day has got to.
pub(super) struct Now {
    pub story: Arc<Story>,
    pub scene: Scene,
    /// What hasn't happened yet, the next first.
    pub coming: VecDeque<Event>,
    /// A window has seen it, so its times stay as they are.
    open: bool,
    spots: HashMap<PlaceId, Spot>,
    view: Option<Viewpoint>,
}

impl Day {
    /// Needs a Tokio runtime around it.
    pub(crate) fn new(kernel: SharedKernel, moment: Moment) -> Self {
        let now = Now::at(Clock::new(moment, kernel.now_ms(), 0), 0);
        let player = Arc::new(Player {
            kernel,
            changed: watch::Sender::new(now.scene.cursor()),
            now: Mutex::new(now),
            woken: Arc::default(),
        });
        tokio::spawn(plays(Arc::downgrade(&player), player.woken.clone()));
        Self(player)
    }

    /// A window opens. With the first one, the moment that was asked for becomes the present.
    pub fn opens(&self, utc_offset_min: i32) {
        let mut now = self.0.now();
        if now.open {
            return;
        }
        let moment = now.story.clock.moment;
        let clock = Clock::new(moment, self.0.kernel.now_ms(), utc_offset_min);
        let fresh = Now::at(clock, now.scene.cursor());
        (now.story, now.scene, now.coming) = (fresh.story, fresh.scene, fresh.coming);
        now.open = true;
        self.0.tell(&now);
    }

    pub fn changed(&self) -> watch::Receiver<u64> {
        self.0.changed.subscribe()
    }

    /// The projects of the day as places, and that they are invented.
    pub fn world(&self) -> World {
        let now = self.0.now();
        let places = now.projects().into_iter().map(|(project, name)| {
            let id = PlaceId(project.0.clone());
            Place {
                spot: now.spots.get(&id).copied(),
                standing: now.scene.standing(&project).unwrap_or(Standing {
                    line: String::new(),
                    since_ms: None,
                    pace: Pace::Quiet,
                    needs: Vec::new(),
                }),
                project: Some(project),
                hint: None,
                name,
                id,
            }
        });
        let real = |at| now.story.clock.real(at);
        let away = now.story.away().map(|(left, came)| Away {
            left_ms: real(left),
            came_ms: real(came),
        });
        World {
            places: places.collect(),
            view: now.view,
            sample: Some(SampleDay { away }),
        }
    }

    /// `false` when there is no such place.
    pub fn place_at(&self, place: &PlaceId, spot: Spot) -> bool {
        let mut now = self.0.now();
        let there = now.projects().iter().any(|(id, _)| id.0 == place.0);
        if there {
            now.spots.insert(place.clone(), spot);
        }
        there
    }

    pub fn look_from(&self, view: Viewpoint) {
        self.0.now().view = Some(view);
    }
}

impl Player {
    pub fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whoever follows hears of it, and whoever plays looks again what comes next.
    pub fn tell(&self, now: &Now) {
        self.changed.send_replace(now.scene.cursor());
        self.woken.notify_one();
    }

    /// Lets everything happen whose time has come. How long it is until the next.
    pub fn play(&self) -> Option<Duration> {
        let mut now = self.now();
        let before = now.scene.cursor();
        let next = now.play(self.kernel.now_ms());
        if now.scene.cursor() != before {
            self.changed.send_replace(now.scene.cursor());
        }
        next
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.woken.notify_one();
    }
}

async fn plays(player: Weak<Player>, woken: Arc<Notify>) {
    while let Some(playing) = player.upgrade() {
        let next = playing.play();
        drop(playing);
        match next {
            Some(next) => tokio::select! {
                () = sleep(next) => {}
                () = woken.notified() => {}
            },
            None => woken.notified().await,
        }
    }
}

impl Now {
    /// The day at its moment. `cursor` is where an earlier scene stopped.
    fn at(clock: Clock, cursor: u64) -> Self {
        let story = Arc::new(Story::open(clock));
        let mut now = Self {
            coming: events(&story).into(),
            scene: Scene::new(story.clone(), cursor),
            story,
            open: false,
            spots: HashMap::new(),
            view: None,
        };
        now.happens_until(clock.moment.at.0);
        now
    }

    /// Nothing more happens before somebody looks.
    fn play(&mut self, real_ms: i64) -> Option<Duration> {
        if !self.open {
            return None;
        }
        let time = self.story.clock.time(real_ms).0;
        self.happens_until(time);
        let next = self.coming.front()?.at.0 - time;
        // The computer may have slept in between, or its clock was set.
        Some(Duration::from_millis(next.clamp(1, MINUTE) as u64))
    }

    fn happens_until(&mut self, time: i64) {
        while let Some(event) = self.coming.pop_front_if(|event| event.at.0 <= time) {
            self.scene.apply(&event);
        }
    }

    /// Those that were there when the day was opened, by name.
    pub fn projects(&self) -> Vec<(ProjectId, String)> {
        let at = self.story.clock.moment.at;
        let there = self
            .story
            .told
            .projects
            .iter()
            .filter(|it| it.started <= at);
        let mut projects: Vec<_> = there
            .map(|it| (ProjectId(it.id.clone()), it.name.clone()))
            .collect();
        projects.sort_by(|a, b| a.1.cmp(&b.1));
        projects
    }
}
