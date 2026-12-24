//! What stays when the window is loaded again: the open files, where someone was in them, and
//! every letter that isn't saved yet.
//!
//! It is kept in this browser, because the service may be what was lost. A file whose name
//! looks private never is. If something typed can't be kept, the browser asks before the
//! window closes.

use leptos::{
    ev,
    prelude::*,
    task::{spawn_local, tick},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use web_sys::Storage;

use super::{
    draft::Standing,
    last::Last,
    pull::{self, Seen, places, rows::Which},
    service,
    state::{Area, File, State, Top, Work},
    text::{Span, Spot, Text},
};

/// The most that is lost if the browser itself ends while someone types.
const WITHIN_MS: i32 = 400;

/// The open files of a project.
#[derive(Default, Serialize, Deserialize)]
struct Pile {
    files: Vec<Page>,
    current: Option<String>,
    /// The chosen pull request, and the one whose lines were in front.
    #[serde(default)]
    pull: Option<Which>,
    #[serde(default)]
    open: Option<Seen>,
    /// Answers for GitHub that nobody has published.
    #[serde(default)]
    comments: Vec<(u64, String)>,
    /// Someone was in what showed.
    #[serde(default)]
    within: bool,
}

#[derive(Serialize, Deserialize)]
struct Page {
    path: String,
    /// Line and place in it, for the start and the end of the selection.
    anchor: (usize, usize),
    head: (usize, usize),
    /// The line at the top, how much of it is hidden, and how far the view is to the right.
    top: Option<(usize, f64, f64)>,
    /// What the last save changed.
    #[serde(default)]
    last: Option<Last>,
}

/// A text that isn't saved, and the one that the typing began from.
#[derive(Serialize, Deserialize)]
pub struct Kept {
    pub mine: String,
    pub base: String,
    /// When the last letter of it was typed.
    #[serde(default)]
    pub at_ms: i64,
}

/// What was last written of a file: its edits, its text and how it stood.
pub type Mark = (u32, u32, Standing);

impl Area {
    /// Keeps everything whenever the window may go away.
    pub fn keep_all(self) {
        if self.world.sample {
            return;
        }
        let hides = window_event_listener(ev::pagehide, move |_| self.keep());
        let leaves = window_event_listener(ev::beforeunload, move |event| {
            self.keep();
            if self.loses() {
                event.prevent_default();
            }
        });
        on_cleanup(move || {
            hides.remove();
            leaves.remove();
        });
    }

    fn keep(&self) {
        // The pagehide listener can be registered before /api/world arrives.
        if self.world.sample_day.get_untracked().is_some() {
            return;
        }
        for work in self.works() {
            work.keep();
        }
    }

    /// Whether something typed would be gone with this window.
    fn loses(&self) -> bool {
        let is_lost = |file: &File| file.draft.is_open() && file.kept.get_value().is_none();
        self.works()
            .iter()
            .any(|work| work.all().iter().any(is_lost))
    }

    fn keep_soon(self) {
        if self
            .keeping
            .try_update_value(|on| std::mem::replace(on, true))
            != Some(false)
        {
            return;
        }
        spawn_local(async move {
            service::wait(WITHIN_MS).await;
            self.keeping.try_set_value(false);
            self.keep();
        });
    }
}

impl Work {
    /// Puts the files of the last time back, and keeps them from now on.
    pub fn take_up(self) {
        if self.area.world.sample || self.area.world.sample_day.get_untracked().is_some() {
            return;
        }
        let pile: Pile = read(&self.pile()).unwrap_or_default();
        let files: Vec<File> = pile.files.iter().map(|page| self.put_page(page)).collect();
        let is_current = |file: &&File| Some(file.path.get_value()) == pile.current;
        self.current.set(files.iter().find(is_current).copied());
        self.files.set(files);
        self.pulls.picked.set(pile.pull);
        self.pulls.open.set(pile.open);
        let comments = self.area.comments;
        comments.put_back(self.place.key, pile.comments);
        if pile.within {
            self.go_on_within();
        }

        // Only what shows is read, and what has something to say about itself.
        Effect::new(move |_| {
            let current = self.current.get();
            let files = self.files.get();
            if self.place.project.with(Option::is_none) {
                return;
            }
            for file in files {
                let is_new = file.state.get_untracked() == State::Loading && !file.was_asked();
                if is_new && (Some(file) == current || self.kept(file).is_some()) {
                    self.read(file);
                }
            }
        });
        Effect::new(move |before: Option<()>| {
            self.current.track();
            self.pulls.picked.track();
            self.pulls.open.track();
            comments.kept(self.place.key);
            for file in self.files.get() {
                file.turn.track();
                file.draft.edits.track();
                file.draft.standing.track();
            }
            if before.is_some() {
                self.area.keep_soon();
            }
        });
    }

    /// The focus goes back to where someone was as soon as that shows, unless they went
    /// somewhere else by then.
    fn go_on_within(self) {
        let shows = Memo::new(move |_| !self.is_empty() || self.pulls.which.with(Option::is_some));
        Effect::new(move |was: Option<bool>| {
            let is_done = was == Some(true);
            if !is_done && shows.get() {
                spawn_local(async move {
                    tick().await;
                    let is_free = document()
                        .active_element()
                        .is_none_or(|active| active.tag_name() == "BODY");
                    if is_free && self.area.world.here() == Some(self.place) {
                        self.go_in();
                    }
                });
            }
            is_done || shows.get()
        });
    }

    fn put_page(&self, page: &Page) -> File {
        let spot = |(line, at)| Spot::new(line, at);
        let file = self.add(&page.path);
        file.span.set(Span {
            anchor: spot(page.anchor),
            head: spot(page.head),
        });
        let top = page
            .top
            .map(|(line, hidden, left)| Top { line, hidden, left });
        file.top.set_value(top);
        file.draft.last.set_value(page.last.clone());
        file
    }

    /// What was typed into a file and never saved.
    pub fn kept(&self, file: File) -> Option<Kept> {
        read(&self.slot(file))
    }

    /// Every file of this project with something kept, also those that aren't open.
    pub fn kept_files(&self) -> Vec<(String, Kept)> {
        let Some(store) = store() else {
            return Vec::new();
        };
        let slots = (0..store.length().unwrap_or(0)).filter_map(|at| store.key(at).ok()?);
        let before = self.slots();
        let paths = slots.filter_map(|slot| Some(slot.strip_prefix(&before)?.to_owned()));
        let kept = paths.filter_map(|path| Some((path.clone(), read(&(before.clone() + &path))?)));
        kept.collect()
    }

    fn keep(&self) {
        let is_kept = |file: &File| !file.private.get_value();
        let files = self.files.get_untracked().into_iter().filter(is_kept);
        let current = self.current.get_untracked().filter(is_kept);
        let (picked, open) = (
            self.pulls.picked.get_untracked(),
            self.pulls.open.get_untracked(),
        );
        let field = match &current {
            Some(file) => Some(file.field()),
            None if open.is_some() => Some(pull::FIELD.to_owned()),
            None => self.pulls.which.get_untracked().as_ref().map(places::field),
        };
        let focus = document().active_element();
        let focus = focus.and_then(|active| active.get_attribute("data-field"));
        let pile = Pile {
            files: files.map(page).collect(),
            within: field.is_some() && field == focus,
            current: current.map(|file| file.path.get_value()),
            pull: picked,
            open,
            comments: untrack(|| self.area.comments.kept(self.place.key)),
        };
        let has_pulls = pile.pull.is_some() || pile.open.is_some() || !pile.comments.is_empty();
        match has_pulls || !pile.files.is_empty() {
            true => drop(write(&self.pile(), &pile)),
            false => forget(&self.pile()),
        }
        for file in self.all() {
            file.notes_time();
            if is_kept(&file) {
                self.keep_draft(file);
            }
        }
    }

    fn keep_draft(&self, file: File) {
        // Its text may still be on the way, and then the store knows more than this window.
        if file.state.get_untracked() != State::Ready {
            return;
        }
        let draft = file.draft;
        let mark = (
            draft.edits.get_untracked(),
            file.turn.get_untracked(),
            draft.standing.get_untracked(),
        );
        let kept = file.kept.get_value();
        if kept == Some(mark) {
            return;
        }
        if draft.is_open() {
            let text = Kept {
                mine: file.text.with_value(Text::whole),
                base: draft.base(),
                at_ms: draft.typed.get_value().1,
            };
            let is_there = write(&self.slot(file), &text);
            file.kept.set_value(is_there.then_some(mark));
        } else if kept.is_some() {
            // Another window may have a draft of its own, which isn't this one's to remove.
            forget(&self.slot(file));
            file.kept.set_value(None);
        }
    }

    fn pile(&self) -> String {
        self.place
            .id
            .with_value(|id| format!("akash.files.{}", id.0))
    }

    fn slot(&self, file: File) -> String {
        file.path.with_value(|path| self.slots() + path)
    }

    /// How every slot for a draft of this project begins.
    fn slots(&self) -> String {
        self.place
            .id
            .with_value(|id| format!("akash.draft.{}/", id.0))
    }
}

impl File {
    /// Something was typed since the last time, so it was typed now.
    fn notes_time(&self) {
        let edits = self.draft.edits.get_untracked();
        if self.draft.typed.get_value().0 != edits {
            let now = js_sys::Date::now() as i64;
            self.draft.typed.set_value((edits, now));
        }
    }
}

fn page(file: File) -> Page {
    let span = file.span.get_untracked();
    let top = file.top.get_value();
    Page {
        path: file.path.get_value(),
        anchor: (span.anchor.line, span.anchor.at),
        head: (span.head.line, span.head.at),
        top: top.map(|top| (top.line, top.hidden, top.left)),
        last: file.draft.last.get_value(),
    }
}

fn store() -> Option<Storage> {
    window().local_storage().ok().flatten()
}

pub fn read<T: DeserializeOwned>(slot: &str) -> Option<T> {
    let text = store()?.get_item(slot).ok().flatten()?;
    serde_json::from_str(&text).ok()
}

/// Whether it is there now. The browser only gives so much room.
pub fn write<T: Serialize>(slot: &str, what: &T) -> bool {
    let put = || {
        store()?
            .set_item(slot, &serde_json::to_string(what).ok()?)
            .ok()
    };
    put().is_some()
}

fn forget(slot: &str) {
    if let Some(store) = store() {
        let _ = store.remove_item(slot);
    }
}
