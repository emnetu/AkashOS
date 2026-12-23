//! What is open in a project, and every step between files.
//!
//! A project keeps each file that was ever opened in it, with its caret and the line at the
//! top. Closing takes a file off the pile but not out of the memory, so it comes back as it
//! was. Every step goes onto the trail of the world, and `Esc` puts back what stood there.

use akash_proto::{Deed, FileState, OpenFile, ProjectFile, ProjectId, Run, RunStepKind, WatchFile};
use akash_space::{Camera, Rect, Size, Slot};
use leptos::{
    prelude::*,
    task::{spawn_local, tick},
};

use super::{
    super::{
        camera::Corner,
        focus,
        layout::{self, CELL, FRAME, GAP},
        state::{At, Key, Place, Thing, World},
        stream::{StreamEvent, StreamRequest},
    },
    away::Away,
    back, diff,
    draft::{Draft, Standing},
    find::{FILE, Find},
    kept::{Kept, Mark},
    page::Page,
    service,
    spot::{Refusal, quantity},
    start::{Start, Turns},
    text::{Span, Target, Text, split},
};
use crate::live;

/// The thing in a place that shows its files.
pub const THING: &str = "code";
/// Its name while no file is open.
pub const TITLE: &str = "Code";
/// What the list of changes is called, which shows while no file is open.
pub const FIRST: &str = "find";
/// The service watches this many files for one window.
const WATCHED: usize = 32;

#[derive(Clone, Copy)]
pub struct Area {
    pub world: World,
    pub find: Find,
    /// The project whose files were used last.
    pub used: RwSignal<Option<Key>>,
    /// The project a question is about, if it isn't the one someone is in.
    pub meant: RwSignal<Option<Key>>,
    /// Goes up when something changed in a project, so that its folder is read again.
    pub news: RwSignal<u32>,
    works: StoredValue<Vec<Work>>,
    /// Open files and drafts are about to be kept.
    pub keeping: StoredValue<bool>,
    pub turns: Turns,
    /// The window onto the world, as large as it is while nobody asks.
    room: RwSignal<Size>,
    pub away: Away,
}

/// The files of one project.
#[derive(Clone, Copy)]
pub struct Work {
    pub area: Area,
    pub place: Place,
    /// Open, in the order they were opened.
    pub files: RwSignal<Vec<File>>,
    /// Without a current file, the comparison or the project itself shows.
    pub current: RwSignal<Option<File>>,
    pub reading: diff::Reading,
    pub page: Page,
    pub start: Start,
    /// Every file that was ever opened here.
    all: StoredValue<Vec<File>>,
    /// As tall as the window, while someone works in it.
    tall: RwSignal<bool>,
}

#[derive(Clone, Copy)]
pub struct File {
    pub key: Key,
    pub path: StoredValue<String>,
    pub state: RwSignal<State>,
    pub text: StoredValue<Text, LocalStorage>,
    /// Goes up when the text is another one, so that it is drawn again.
    pub turn: RwSignal<u32>,
    pub span: RwSignal<Span>,
    /// Without one, the caret goes to the middle.
    pub top: StoredValue<Option<Top>>,
    /// Goes up when the view has to go to `top`, or to the caret.
    pub go: RwSignal<u32>,
    /// It was deleted after it had been opened.
    pub gone: RwSignal<bool>,
    /// The person chose to open it although its name looks private.
    pub private: StoredValue<bool>,
    /// What was typed here, compared with the file on disk.
    pub draft: Draft,
    /// The state of the file on disk that `draft` knows.
    pub revision: StoredValue<String>,
    /// What this browser keeps of the draft, in case the window goes away.
    pub kept: StoredValue<Option<Mark>>,
    /// Where to go once the text is there.
    wanted: StoredValue<Option<Target>>,
    asked: StoredValue<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Loading,
    Ready,
    Refused(Refusal),
}

/// The line at the top of the view, and how much of it is out of sight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Top {
    pub line: usize,
    pub hidden: f64,
    pub left: f64,
}

/// What stood there before a step.
struct Shown {
    files: Vec<File>,
    current: Option<(File, Span, Option<Top>)>,
    comparing: bool,
    tall: bool,
}

impl PartialEq for File {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl From<live::Refused> for Refusal {
    fn from(refused: live::Refused) -> Self {
        Self {
            status: refused.status,
            message: refused.message,
        }
    }
}

impl Area {
    /// The one of this window. Whoever asks first makes it.
    pub fn of(world: World) -> Self {
        world.lasting(|| {
            use_context::<Self>().unwrap_or_else(|| {
                let area = Self::new(world);
                provide_context(area);
                area
            })
        })
    }

    fn new(world: World) -> Self {
        let area = Self {
            world,
            find: Find::new(),
            used: RwSignal::new(None),
            meant: RwSignal::new(None),
            news: RwSignal::new(0),
            works: StoredValue::new(Vec::new()),
            keeping: StoredValue::new(false),
            turns: Turns::new(),
            room: RwSignal::new(world.view.screen()),
            away: Away::new(),
        };
        // The list of the asking field takes a part of the window, and gives it back.
        Effect::new(move |_| {
            let sky = world.view.sky.get();
            if !world.asking.is_open() {
                area.room.set(sky);
            }
        });
        area.find.follow(area);
        area.keep_all();
        area.away.begin(area);
        back::meet(area);
        area
    }

    /// The projects whose files were ever asked for.
    pub fn works(&self) -> Vec<Work> {
        self.works.try_get_value().unwrap_or_default()
    }

    pub fn work(&self, place: Place) -> Work {
        let known = |works: &Vec<Work>| works.iter().find(|work| work.place == place).copied();
        self.works.with_value(known).unwrap_or_else(|| {
            let work = self.world.lasting(|| Work::new(*self, place));
            self.works.update_value(|works| works.push(work));
            work
        })
    }

    /// Where a question looks: in the project it names, the one someone is in, the one they
    /// used last, or the one in the middle of the window.
    pub fn searched(&self) -> Option<Work> {
        let world = self.world;
        if world.sample {
            return None;
        }
        let open = |place: &Place| place.project.with_untracked(Option::is_some);
        let known = |key: Option<Key>| key.and_then(|key| world.place(key)).filter(open);
        let place = known(self.meant.get_untracked())
            .or_else(|| world.here().filter(open))
            .or_else(|| known(self.used.get_untracked()))
            .or_else(|| world.nearest_place().filter(open))
            .or_else(|| {
                let places = world.places.get_untracked();
                places.into_iter().find(open)
            })?;
        Some(self.work(place))
    }

    // Questions in the one asking field.

    pub fn ask(&self, words: &str) {
        let world = self.world;
        if self.searched().is_none() {
            world.say("No project is open in this window.", None);
            return;
        }
        world.asking.begin_with(world, words);
    }

    /// Asks for a line in the file someone is in.
    pub fn ask_line(&self) {
        match self.searched().and_then(|work| work.current_path()) {
            Some(path) => self.ask(&format!("{path}:")),
            None => self.ask(FILE),
        }
    }

    /// Saves the file someone is in, and no other.
    pub fn save(&self) {
        let world = self.world;
        let work = world.here().filter(|_| world.inside.get_untracked());
        let work = work.map(|place| self.work(place));
        let file = work.and_then(|work| Some((work, work.current.get_untracked()?)));
        let Some((work, _)) = file else {
            world.say("No open file to save.", None);
            return;
        };
        let at = world.at.get_untracked().thing;
        if work.thing().is_some_and(|thing| at == Some(thing.key)) {
            work.save();
        } else {
            world.say("Focus the file to save it. No changes written.", None);
        }
    }

    pub fn turn(&self, by: isize) {
        match self.searched() {
            Some(work) if work.files.with_untracked(|files| !files.is_empty()) => work.turn(by),
            _ => self.ask(FILE),
        }
    }

    pub fn wants(&self, request: &mut StreamRequest) {
        let mut files = Vec::new();
        for work in self.works() {
            let current = work.current.get_untracked();
            let others = work.files.get_untracked().into_iter().rev();
            let others = others.filter(|file| Some(*file) != current);
            files.extend(current.into_iter().map(|file| (0, work, file)));
            files.extend(others.enumerate().map(|(at, file)| (at + 1, work, file)));
        }
        files.sort_by_key(|(rank, ..)| *rank);
        let files = files.into_iter().filter_map(|(_, work, file)| {
            // One that was deleted while the window was closed has nothing to begin from.
            let is_there = file.state.get_untracked() == State::Ready
                && !file.revision.with_value(String::is_empty);
            Some(WatchFile {
                project_id: work.project().filter(|_| is_there)?,
                path: file.path.get_value(),
                revision: file.revision.get_value(),
                allow_private: file.private.get_value(),
            })
        });
        let room = WATCHED.saturating_sub(request.files.len());
        request.files.extend(files.take(room));
    }

    pub fn hears(&self, event: &StreamEvent) {
        let event = match event {
            StreamEvent::File { event } => event,
            StreamEvent::World => return self.news.update(|news| *news += 1),
            StreamEvent::Runs(updates) => return self.hears_of(&updates.runs),
            StreamEvent::Terminal { .. }
            | StreamEvent::Machine { .. }
            | StreamEvent::Memory { .. }
            | StreamEvent::Checkpoints { .. } => return,
        };
        let Some(place) = self.world.place_of(&event.project_id) else {
            return;
        };
        let work = self.work(place);
        let Some(file) = work.known(&event.path) else {
            return;
        };
        match &event.state {
            // While a file is being saved, this is most likely that save. Its answer asks
            // the service to look again.
            FileState::Changed { .. } if file.draft.saving.get_untracked() => {}
            FileState::Changed { revision } if file.revision.get_value() != *revision => {
                work.read(file);
            }
            FileState::Changed { .. } => file.gone.set(false),
            FileState::Missing => file.gone.set(true),
            FileState::Unavailable | FileState::Ended => {}
        }
        self.news.update(|news| *news += 1);
    }

    /// An agent's work that goes into a project and out again changes its files, but not
    /// what is said about it, so nothing else tells of that.
    fn hears_of(&self, runs: &[Run]) {
        let moved =
            |run: &&Run| matches!(run.last.kind, RunStepKind::Applied | RunStepKind::Undone);
        for run in runs.iter().filter(moved) {
            let project = run.project_id.as_ref();
            if let Some(place) = project.and_then(|project| self.world.place_of(project)) {
                self.work(place).look_again();
            }
        }
    }
}

impl Work {
    fn new(area: Area, place: Place) -> Self {
        let work = Self {
            area,
            place,
            files: RwSignal::new(Vec::new()),
            current: RwSignal::new(None),
            reading: diff::Reading::new(),
            page: Page::new(),
            start: Start::new(),
            all: StoredValue::new(Vec::new()),
            tall: RwSignal::new(false),
        };
        Effect::new(move |_| work.fit());
        Effect::new(move |_| {
            work.place.things.track();
            let (title, line) = match work.current.get() {
                Some(file) => (file.path.get_value(), file.long().unwrap_or_default()),
                None if work.reading.open.get() => {
                    (TITLE.to_owned(), "Changes since the last commit".to_owned())
                }
                None => (TITLE.to_owned(), "No file open".to_owned()),
            };
            if let Some(thing) = work.thing() {
                thing.title.set(title);
                thing.line.set(line);
            }
        });
        work.take_up();
        work
    }

    pub fn project(&self) -> Option<ProjectId> {
        self.place.project.get_untracked()
    }

    /// Neither a file nor a comparison is open.
    pub fn is_empty(&self) -> bool {
        self.current.with(Option::is_none) && !self.reading.open.get()
    }

    pub fn thing(&self) -> Option<Thing> {
        self.place.things.with_untracked(|things| {
            let is_it = |thing: &&Thing| thing.id.with_value(|id| id == THING);
            things.iter().find(is_it).copied()
        })
    }

    /// Every file that was ever opened here, also the closed ones.
    pub fn all(&self) -> Vec<File> {
        self.all.get_value()
    }

    pub fn add(&self, path: &str) -> File {
        let world = self.area.world;
        let file = world.lasting(|| File::new(world.key(), path));
        self.all.update_value(|all| all.push(file));
        file
    }

    /// A file that was opened here before.
    pub fn known(&self, path: &str) -> Option<File> {
        self.all.with_value(|all| {
            let is_it = |file: &&File| file.path.with_value(|own| own == path);
            all.iter().find(is_it).copied()
        })
    }

    pub fn current_path(&self) -> Option<String> {
        let file = self.current.get_untracked()?;
        Some(file.path.get_value())
    }

    /// Asks something about this project, wherever someone is.
    pub fn ask(&self, words: &str) {
        self.area.meant.set(Some(self.place.key));
        self.area.ask(words);
    }

    pub fn ask_line(&self) {
        self.area.meant.set(Some(self.place.key));
        self.area.ask_line();
    }

    // Steps. Each of them can be taken back.

    pub fn compare(&self, path: Option<String>) {
        self.area.world.draw_place(self.place);
        if self.current.get_untracked().is_some() || !self.reading.open.get_untracked() {
            self.step();
            self.current.set(None);
        }
        self.reading.start(path);
        self.go_in();
    }

    pub fn close_comparison(&self) {
        self.step();
        self.reading.open.set(false);
        self.current
            .set(self.files.with_untracked(|files| files.last().copied()));
        self.go_in();
    }

    /// Opens a file, and goes to a line if one is meant.
    pub fn open(&self, path: &str, target: Option<Target>) {
        self.area.world.draw_place(self.place);
        self.step();
        let file = self.known(path).unwrap_or_else(|| self.add(path));
        let is_open = self.files.with_untracked(|files| files.contains(&file));
        if !is_open {
            self.files.update(|files| files.push(file));
        }
        let is_ready = file.state.get_untracked() == State::Ready;
        match target {
            Some(target) if is_ready => file.aim(target),
            Some(_) => file.wanted.set_value(target),
            None => {}
        }
        if !(is_open && is_ready) {
            self.read(file);
        }
        self.current.set(Some(file));
        self.go_in();
    }

    /// Opens a file although its name looks private.
    pub fn open_anyway(&self, file: File) {
        file.private.set_value(true);
        self.try_again(file);
    }

    /// Asks again for a file that didn't come.
    pub fn try_again(&self, file: File) {
        self.read(file);
        self.keep_focus(file);
    }

    pub fn turn_to(&self, file: File) {
        if self.current.get_untracked() != Some(file) {
            self.step();
            self.current.set(Some(file));
        }
        self.go_in();
    }

    /// The next open file, or the one before.
    pub fn turn(&self, by: isize) {
        let files = self.files.get_untracked();
        let current = self.current.get_untracked();
        let next = match files.iter().position(|file| Some(*file) == current) {
            Some(at) => (at as isize + by).rem_euclid(files.len() as isize) as usize,
            None if by < 0 => files.len().saturating_sub(1),
            None => 0,
        };
        if let Some(file) = files.get(next) {
            self.turn_to(*file);
        }
    }

    pub fn close(&self, file: File) {
        self.step();
        let files = self.files.get_untracked();
        let at = files.iter().position(|open| *open == file).unwrap_or(0);
        let left: Vec<File> = files.into_iter().filter(|open| *open != file).collect();
        if self.current.get_untracked() == Some(file) {
            self.current.set(left.get(at).or(left.last()).copied());
        }
        self.files.set(left);
        self.area.world.stream.listen_again();
        self.go_in();
        if let Some(project) = self.project().filter(|_| file.draft.is_open()) {
            let path = file.path.get_value();
            let told = format!("Draft kept in {path}. Nothing was saved.");
            let line = None;
            let again = Deed::OpenFile {
                project,
                path,
                line,
            };
            self.area.world.say(told, Some(again));
        }
    }

    fn step(&self) {
        let world = self.area.world;
        let work = *self;
        let current = self.current.get_untracked();
        let was = Shown {
            files: self.files.get_untracked(),
            current: current.map(|file| (file, file.span.get_untracked(), file.top.get_value())),
            comparing: self.reading.open.get_untracked(),
            tall: self.tall.get_untracked(),
        };
        focus::remember(world);
        world.trail.step(world, move || work.put_back(was));
    }

    fn put_back(&self, was: Shown) {
        self.files.set(was.files);
        self.reading.open.set(was.comparing);
        self.current.set(was.current.map(|(file, ..)| file));
        if let Some((file, span, top)) = was.current {
            let span = file.text.with_value(|text| text.clamp_span(span));
            file.span.set(span);
            file.top.set_value(top);
            file.go.update(|go| *go += 1);
        }
        self.tall.set(was.tall);
        self.stand();
        self.area.world.stream.listen_again();
    }

    /// Brings the view and the caret to what shows now.
    pub fn go_in(&self) {
        let world = self.area.world;
        if world.here() != Some(self.place) || !world.inside.get_untracked() {
            world.visit(self.place);
        }
        self.area.used.set(Some(self.place.key));
        let Some(thing) = self.thing() else { return };
        self.place.last.set_value(Some(thing.key));
        world.at.set(At {
            place: Some(self.place.key),
            thing: Some(thing.key),
        });
        self.tall.set(true);
        self.stand();
        world.fill(thing);
        self.look(thing);
        let field = match self.current.get_untracked() {
            Some(file) => file.field(),
            None if self.reading.open.get_untracked() => diff::FIELD.to_owned(),
            None => return focus::to_part(world, thing, FIRST),
        };
        focus::to_field(world, thing, field);
    }

    /// Goes to the choice between two versions of a file.
    pub fn to_choice(self, file: File) {
        if let Some(thing) = self.thing() {
            focus::to_field(self.area.world, thing, file.choice());
        }
    }

    /// A button goes away once it was pressed. Whoever did that with the keyboard goes to the
    /// next choice, or back into the text.
    pub fn go_on(self, file: File) {
        let world = self.area.world;
        let Some(thing) = self.thing() else { return };
        let at = document().active_element();
        let at = at.and_then(|element| element.get_attribute("data-field"));
        if at == Some(file.field()) {
            return;
        }
        spawn_local(async move {
            tick().await;
            let is_done = file.draft.clashes.with_untracked(Vec::is_empty);
            let field = if is_done { file.field() } else { file.choice() };
            focus::to_field(world, thing, field);
        });
    }

    /// What had the focus is about to be drawn anew, and the new one takes it.
    fn keep_focus(&self, file: File) {
        let world = self.area.world;
        let Some(thing) = self.thing() else { return };
        let is_here = self.current.get_untracked() == Some(file)
            && world.at.get_untracked().thing == Some(thing.key)
            && !world.asking.is_open();
        if is_here {
            spawn_local(async move {
                tick().await;
                focus::to_field(world, thing, file.field());
            });
        }
    }

    // Room.

    /// Where the code stands in its place. It takes the whole width, because lines are
    /// long, and all the height of the window while someone works in it.
    fn rect(&self, tall: bool) -> Rect {
        let table = self.place.table.get_untracked();
        let room = self.area.room.get_untracked();
        let least = table.front - table.head;
        let width = (room.w - 2.0 * GAP).clamp(FRAME.w / 2.0, FRAME.w);
        let height = if tall {
            (room.h - 2.0 * GAP).clamp(least, self.below(width).max(least))
        } else {
            least
        };
        Rect::new(0.0, table.head, width, height)
    }

    /// How tall the code can be before it covers what stands below it: a question, something
    /// that was opened there, or the next place.
    fn below(&self, width: f64) -> f64 {
        let table = self.place.table.get_untracked();
        let least = table.front - table.head;
        if table.foot > 0.0 {
            return least;
        }
        let world = self.area.world;
        let corner = layout::corner(self.place.spot.get_untracked());
        let (left, top) = (corner.x, corner.y + table.head);
        let open = world.loose.get_untracked();
        open.into_iter()
            .filter(|thing| thing.placed.get_untracked())
            .map(|thing| world.rect(thing))
            .filter(|rect| rect.x < left + width && rect.right() > left)
            .filter(|rect| rect.y >= top + least)
            .map(|rect| rect.y - top - GAP)
            .fold(least + CELL.h - FRAME.h - GAP, f64::min)
    }

    fn stand(&self) {
        let alone = self.place.things.with_untracked(|things| things.len() == 1);
        let Some(thing) = self.thing().filter(|_| alone) else {
            return;
        };
        let rect = self.rect(self.tall.get_untracked());
        if thing.slot.with_untracked(|slot| slot.rect != rect) {
            thing.slot.set(Slot { rect, scale: 1.0 });
        }
    }

    /// Keeps the height right wherever someone goes. A click into the code from further
    /// away moves nothing under the hand, so it only grows if all of it would be in sight.
    fn fit(&self) {
        let world = self.area.world;
        let at = world.at.get();
        self.area.room.track();
        self.place.things.track();
        self.place.table.track();
        let Some(thing) = self.thing() else { return };
        if at.thing != Some(thing.key) {
            self.tall.set(false);
        } else if !self.tall.get_untracked() {
            let corner = layout::corner(self.place.spot.get_untracked());
            let rect = self.rect(true);
            let rect = Rect::new(rect.x + corner.x, rect.y + corner.y, rect.w, rect.h);
            let view = world.view;
            if view.goal().eye(view.screen()).holds(&rect) {
                self.tall.set(true);
            } else if view.is_at(world.camera_for(at)) {
                self.tall.set(true);
                self.stand();
                self.look(thing);
            }
        }
        self.stand();
    }

    /// Moves the view no more than it takes to have the code in sight at its real size.
    /// The list of the asking field may still be closing, so this reckons with the window
    /// as it will be.
    fn look(&self, thing: Thing) {
        let world = self.area.world;
        let view = world.view;
        let room = self.area.room.get_untracked();
        let goal = Corner::of(view.goal(), view.screen()).camera(room);
        let near = Camera {
            zoom: goal.zoom.max(1.0),
            ..goal
        };
        let shown = near.showing(world.rect(thing), room, GAP, 1.0);
        view.fly(Corner::of(shown, room).camera(view.screen()));
    }

    // What the service says.

    pub fn read(&self, file: File) {
        let Some(project_id) = self.project() else {
            return;
        };
        if file.state.get_untracked() != State::Ready {
            file.state.set(State::Loading);
        }
        let turn = file.next_turn();
        let work = *self;
        spawn_local(async move {
            let question = OpenFile {
                project_id,
                path: file.path.get_value(),
                allow_private: file.private.get_value(),
            };
            let answer = service::ask::<ProjectFile>("/api/live/read", &question, None).await;
            // A later question has taken over.
            if file.asked.get_value() != turn {
                return;
            }
            let is_first = file.state.get_untracked() != State::Ready;
            let kept = is_first.then(|| work.kept(file)).flatten();
            match (answer, kept) {
                (Ok(read), kept) => file.arrived(read, kept),
                (Err(refused), Some(kept)) if refused.status == Some(404) => file.outlived(&kept),
                (Err(refused), _) => {
                    if file.refused(refused.into()) {
                        work.keep_focus(file);
                    }
                }
            }
            work.area.world.stream.listen_again();
        });
    }
}

impl File {
    pub fn new(key: Key, path: &str) -> Self {
        Self {
            key,
            path: StoredValue::new(path.to_owned()),
            state: RwSignal::new(State::Loading),
            text: StoredValue::new_local(Text::new("")),
            turn: RwSignal::new(0),
            span: RwSignal::new(Span::default()),
            top: StoredValue::new(None),
            go: RwSignal::new(0),
            gone: RwSignal::new(false),
            private: StoredValue::new(false),
            draft: Draft::new(),
            revision: StoredValue::new(String::new()),
            kept: StoredValue::new(None),
            wanted: StoredValue::new(None),
            asked: StoredValue::new(0),
        }
    }

    /// What the focus finds it by, even when it was drawn anew.
    pub fn field(&self) -> String {
        format!("file-{}", self.key)
    }

    /// The first answer to two versions of it.
    pub fn choice(&self) -> String {
        format!("choice-{}", self.key)
    }

    /// Whatever was asked about it before counts no longer.
    pub fn next_turn(&self) -> u32 {
        let turn = self.asked.get_value().wrapping_add(1);
        self.asked.set_value(turn);
        turn
    }

    pub fn was_asked(&self) -> bool {
        self.asked.get_value() != 0
    }

    /// "41 lines", once the text is there.
    pub fn long(&self) -> Option<String> {
        self.turn.track();
        self.draft.edits.track();
        (self.state.get() == State::Ready).then(|| {
            self.text.with_value(|text| match text.is_empty() {
                true => "Empty file".to_owned(),
                false => quantity(text.count(), "line"),
            })
        })
    }

    /// Selects what is meant, and brings it to the middle.
    pub fn aim(&self, target: Target) {
        self.span
            .set(self.text.with_value(|text| target.span(text)));
        self.top.set_value(None);
        self.go.update(|go| *go += 1);
    }

    /// With what was typed into it before the window was loaded again.
    fn arrived(&self, read: ProjectFile, kept: Option<Kept>) {
        let was_there = self.state.get_untracked() == State::Ready;
        self.gone.set(false);
        if was_there && self.revision.get_value() == read.revision {
            return;
        }
        self.is_at(read.revision);
        if was_there {
            self.hear(split(&read.text).0);
            return;
        }
        match kept {
            Some(kept) => {
                self.restore(&kept);
                self.hear(split(&read.text).0);
                let is_draft = self.draft.standing.get_untracked() == Standing::Draft;
                if is_draft && self.draft.note.with_untracked(Option::is_none) {
                    self.draft.say("Draft restored.");
                }
            }
            None => self.begin(Text::new(&read.text)),
        }
        self.show();
    }

    /// The file was deleted while the window was closed, but not what was typed into it.
    fn outlived(&self, kept: &Kept) {
        self.restore(kept);
        self.gone.set(true);
        self.show();
    }

    fn restore(&self, kept: &Kept) {
        self.resume(Text::new(&kept.mine), split(&kept.base).0);
        self.draft.typed.set_value((0, kept.at_ms));
        self.kept.set_value(Some((0, 0, Standing::Draft)));
    }

    /// The text is there for the first time.
    fn show(&self) {
        let wanted = self.wanted.get_value();
        self.wanted.set_value(None);
        self.span.update(|span| {
            *span = self.text.with_value(|text| match wanted {
                Some(target) => target.span(text),
                None => text.clamp_span(*span),
            });
        });
        if wanted.is_some() {
            self.top.set_value(None);
        }
        self.state.set(State::Ready);
        self.turn.update(|turn| *turn += 1);
    }

    /// Whether something else shows now in place of the lines. A text that is already there
    /// stays, whatever the service says.
    fn refused(&self, refusal: Refusal) -> bool {
        if self.state.get_untracked() == State::Ready {
            if refusal.status == Some(404) {
                self.gone.set(true);
            }
            return false;
        }
        self.state.set(State::Refused(refusal));
        true
    }
}
