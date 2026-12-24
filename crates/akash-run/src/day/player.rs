//! The day as it goes on. All of it is in memory: there is no project folder, no copy and
//! nothing to save.

mod undo;

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

use akash_kernel::SharedKernel;
use akash_proto::{
    Away, Pace, Place, PlaceId, ProjectId, RunId, SampleDay, Spot, Standing, Viewpoint, World,
};
use tokio::{
    sync::{Notify, watch},
    time::sleep,
};

use super::{
    after::After,
    clock::Clock,
    events::{Event, What, events},
    pulls::Plans,
    scene::Scene,
    story::Story,
    when::{MINUTE, Moment, Time},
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
    pub after: Arc<After>,
    /// What hasn't happened yet, the next first.
    coming: VecDeque<Event>,
    /// Whoever the person has stopped.
    pub held: HashMap<RunId, Held>,
    /// What an agent has taken up already, by what it was about.
    pub done: HashSet<(RunId, String)>,
    /// How often the person has said something.
    pub said: u32,
    pub plans: Plans,
    before_answer: Option<Box<undo::BeforeAnswer>>,
    /// A window has seen it, so its times stay as they are.
    open: bool,
    spots: HashMap<PlaceId, Spot>,
    view: Option<Viewpoint>,
}

/// What an agent would have done if it hadn't been stopped.
#[derive(Clone)]
pub(super) struct Held {
    since: Time,
    /// It stopped because this one above it was.
    pub with: Option<RunId>,
    events: Vec<Event>,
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
        *now = Now {
            open: true,
            spots: std::mem::take(&mut now.spots),
            view: now.view,
            ..Now::at(clock, now.scene.cursor())
        };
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
            after: Arc::new(After::read()),
            held: HashMap::new(),
            done: HashSet::new(),
            said: 0,
            plans: Plans::default(),
            before_answer: None,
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

    pub fn happens_until(&mut self, time: i64) {
        while let Some(event) = self.coming.pop_front_if(|event| event.at.0 <= time) {
            self.scene.apply(&event);
            self.follows(&event);
        }
    }

    /// What the person does happens at once.
    pub fn does(&mut self, at: Time, who: &RunId, what: What) {
        let who = who.clone();
        let event = Event { at, who, what };
        self.scene.apply(&event);
        self.follows(&event);
    }

    /// `later` milliseconds from `now`, or from when whoever does it goes on.
    pub fn plan(&mut self, now: Time, later: i64, who: &RunId, what: What) {
        let who = who.clone();
        let at = Time(now.0 + later);
        let mut event = Event { at, who, what };
        let doer = self.doer(&event);
        if let Some(held) = doer.and_then(|doer| self.held.get_mut(&doer)) {
            event.at = Time(held.since.0 + later);
            held.events.push(event);
        } else {
            self.insert(event);
        }
    }

    fn insert(&mut self, event: Event) {
        let place = self.coming.partition_point(|it| it.at <= event.at);
        self.coming.insert(place, event);
    }

    /// Whose work this is. Whoever hasn't started yet is started by the one above.
    fn doer(&self, event: &Event) -> Option<RunId> {
        let who = match &event.what {
            What::Hears { from, .. } => from.as_ref()?,
            What::Pull { number, change } if self.scene.pulls.is_from_outside(*number, change) => {
                return None;
            }
            _ => &event.who,
        };
        let mut agent = self.story.agent(&who.0);
        while let Some(it) = agent.filter(|it| self.scene.actor(&it.id).is_none()) {
            agent = self.story.above(it);
        }
        agent.map(|agent| agent.id.clone())
    }

    /// What only the files had for it doesn't come any more.
    pub fn nothing_else(&mut self, who: &RunId) {
        let pulls = &self.scene.pulls;
        let stays = |event: &Event| {
            let told = match &event.what {
                What::Hears { .. } | What::Reads { .. } => true,
                What::Answers { .. } | What::Listens => true,
                What::Pull { number, change } => pulls.is_from_outside(*number, change),
                _ => false,
            };
            told || event.who != *who
        };
        self.coming.retain(stays);
        if let Some(held) = self.held.get_mut(who) {
            held.events.retain(stays);
        }
    }

    /// Nothing more comes from it until it goes on.
    pub fn hold(&mut self, who: &RunId, since: Time, with: Option<RunId>) {
        let coming = std::mem::take(&mut self.coming);
        let (events, others): (Vec<_>, Vec<_>) = coming
            .into_iter()
            .partition(|event| self.doer(event).as_ref() == Some(who));
        self.coming = others.into();
        let held = Held {
            since,
            with,
            events,
        };
        self.held.insert(who.clone(), held);
    }

    /// It goes on: everything it had before it comes as much later as it was stopped.
    pub fn release(&mut self, who: &RunId, at: Time) {
        let Some(held) = self.held.remove(who) else {
            return;
        };
        for mut event in held.events {
            event.at.0 += at.0 - held.since.0;
            if let What::Hears { sent, .. } = &mut event.what {
                *sent = None;
            }
            self.insert(event);
        }
    }

    /// These agents go, and nothing more comes from them.
    pub fn remove(&mut self, who: &[RunId]) {
        self.forget_answer();
        let coming = std::mem::take(&mut self.coming);
        let stays = |event: &Event| self.doer(event).is_none_or(|doer| !who.contains(&doer));
        self.coming = coming.into_iter().filter(stays).collect();
        self.held.retain(|id, _| !who.contains(id));
        self.scene.remove(who);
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
