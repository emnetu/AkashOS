//! What comes of a question. It stands beside what it is about, like anything that was
//! opened, and stays in the world once somebody keeps it.
//!
//! | File | What it is |
//! | --- | --- |
//! | `question` | asking, and where the answer stands |
//! | `frame` | one answer: its sentence, its pieces, and where it came from |
//! | `words` | what somebody says about it afterwards, in the room that was kept for that |
//! | `said`, `room` | what stands above and below the pieces, and how much room it all takes |
//! | `way` | what leads on from it |
//! | `proof` | an answer from what AkashOS keeps itself: its sentence and its records |
//! | `mail`, `note`, `numbers`, `pictures`, `tasks` | the pieces, one file for each kind of thing |
//! | `rows` | anything as a table, for what has no piece of its own |
//! | `parts` | what the pieces are drawn with |
//! | `waiting` | before there is an answer, and when there is none |
//! | `recalled` | what a memory answers |
//! | `project`, `whom` | a question that somebody reads a project for, and who that is |
//! | `reading`, `attend` | how far they are, and whether somebody waits for it here |
//! | `kept` | answers that stand in the world again the next time |
//! | `along`, `slide` | reading an answer that is taller than the window |
//! | `prepared` | what is painted before the first of them |

mod along;
mod attend;
mod events;
mod frame;
mod kept;
mod mail;
mod note;
mod numbers;
mod parts;
mod pictures;
mod prepared;
mod project;
mod proof;
mod question;
mod reading;
mod recalled;
mod room;
mod rows;
mod said;
mod slide;
mod tasks;
mod waiting;
mod way;
mod whom;
mod words;

use std::{collections::HashMap, sync::Arc};

use akash_proto::{
    Ask, AskRequest, DrillTarget, Item, ItemId, Notice, NoticeReason, RunId, Stage, ViewSpec, Words,
};
use akash_space::Size;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::AbortController;

use super::{
    areas, focus, memory,
    state::{Key, Thing, World},
    system::connect::{self, Composer},
};
use crate::{
    canvas::cards::format::Clock,
    live::{self, Answer, Heard},
};
use along::Along;
pub use kept::{on_desk, restore};
pub use prepared::Prepared;
pub use project::{follow, needs};
pub use question::{found, offer, related, run};
use way::{Drill, Here, Way};
use words::Spoken;

/// It is never narrower than this.
const NARROW: f64 = 460.0;
/// The name of the whole of it, and of everything in it that goes once the answer comes.
/// Whoever pressed that finds themselves in the answer, and not nowhere.
const WHOLE: &str = "answer";

/// What all answers in the window share.
#[derive(Clone, Copy)]
pub struct Answers {
    /// Items changed since the answers with them were made, so that all of them agree. Each
    /// with the moment since when it has been like that.
    latest: RwSignal<HashMap<ItemId, (Item, i64)>>,
    /// What was asked and doesn't stand in the world yet.
    coming: StoredValue<Vec<String>>,
    asked: StoredValue<u32>,
    /// Whose answers somebody stands in front of, or waits for right there.
    attended: RwSignal<Vec<(Key, RunId)>>,
    /// Requests that are out.
    out: RwSignal<usize>,
}

impl Answers {
    pub fn new() -> Self {
        Self {
            latest: RwSignal::new(HashMap::new()),
            coming: StoredValue::new(Vec::new()),
            asked: StoredValue::new(0),
            attended: RwSignal::new(Vec::new()),
            out: RwSignal::new(0),
        }
    }

    /// It has been like this since then. Something that was put back to how it was carries
    /// its old date again, so that alone doesn't tell.
    pub fn is_now(self, item: Item, since_ms: i64) {
        self.latest.update(|latest| {
            latest.insert(item.id.clone(), (item, since_ms));
        });
    }

    /// What `item` has become since it was read for an answer.
    fn now(self, item: &Item) -> Option<Item> {
        self.latest.with(|latest| {
            let (now, since_ms) = latest.get(&item.id)?;
            (*since_ms >= item.updated_ms).then(|| now.clone())
        })
    }
}

/// The question that a thing answers, letter by letter. The field shows it while somebody is
/// at the answer.
pub fn asks(world: World, thing: Key) -> Option<String> {
    let find = |loose: &Vec<Thing>| loose.iter().find(|it| it.key == thing).copied();
    match world.loose.with(find)?.body.get_value() {
        areas::Body::Answer(body) => body.question(),
        _ => None,
    }
}

/// How many questions somebody is at work on, down to the last word about them. One counts
/// from `Enter` until its answer is over or was closed. Whoever reads a project for it and
/// waits for the person isn't at work.
pub fn at_work(world: World) -> usize {
    let read_for = |thing: &&Thing| match thing.body.get_value() {
        areas::Body::Answer(body) => body.is_read_for(world),
        _ => false,
    };
    let reads = |loose: &Vec<Thing>| loose.iter().filter(read_for).count();
    world.answers.out.get() + world.loose.with(reads)
}

/// A request that is out, for as long as this exists.
struct Out(RwSignal<usize>);

impl Out {
    fn new(world: World) -> Self {
        let out = world.answers.out;
        out.update(|out| *out += 1);
        Self(out)
    }
}

impl Drop for Out {
    fn drop(&mut self) {
        self.0.try_update(|out| *out -= 1);
    }
}

/// What was asked, and whom.
#[derive(Clone)]
enum Asks {
    /// The service. It looks through everything AkashOS keeps.
    Service(Ask),
    /// Somebody who reads a project for it.
    Reader(project::Asked),
}

impl From<Ask> for Asks {
    fn from(ask: Ask) -> Self {
        Self::Service(ask)
    }
}

#[derive(Clone)]
enum State {
    Asking {
        stage: Stage,
        locally: bool,
    },
    /// Somebody reads a project for it. Nobody is named until the service has said who.
    Reading(Option<RunId>),
    Nothing(Notice),
    There(Arc<ViewSpec>),
    /// It was closed. The answer can be large, so it isn't held on to.
    Gone,
}

impl State {
    fn width(&self) -> f64 {
        match self {
            // It takes the room of an answer from the start, so that nothing moves when the
            // answer comes.
            Self::Asking { .. } | Self::Reading(_) => room::WIDE,
            Self::There(view) => room::width(view),
            Self::Nothing(_) => room::SENTENCE,
            Self::Gone => NARROW,
        }
    }

    /// What it says from far away.
    fn line(&self) -> String {
        match self {
            Self::Asking { .. } => "Asking\u{2026}".into(),
            Self::Reading(_) => "Reading\u{2026}".into(),
            Self::Nothing(notice) if notice.reason == NoticeReason::Memory => notice.detail.clone(),
            Self::Nothing(notice) => notice.title.clone(),
            Self::There(view) => said::line(view),
            Self::Gone => String::new(),
        }
    }
}

/// A question, and what came of it.
#[derive(Clone, Copy)]
pub struct Body {
    /// No wider than there is room where it was asked, so that its text keeps its size.
    most: f64,
    asks: StoredValue<Asks>,
    /// Who was available when this request went out, not when the answer arrived.
    composer: StoredValue<Composer>,
    state: RwSignal<State>,
    /// What somebody says about the answer, or is about to. The answer has room for it.
    spoken: RwSignal<Option<Spoken>>,
    /// Nothing more comes, neither an answer nor a word about it.
    over: RwSignal<bool>,
    asking: StoredValue<Option<AbortController>, LocalStorage>,
    out: StoredValue<Option<Out>>,
    /// Somebody asked for it in this window, and it wasn't kept from before.
    asked: bool,
}

impl Body {
    fn new(world: World, asks: Asks) -> Self {
        Self {
            most: room::column(world.widest()).max(NARROW),
            asks: StoredValue::new(asks),
            composer: StoredValue::new(Composer::Local),
            state: RwSignal::new(State::Asking {
                stage: Stage::Listening,
                locally: false,
            }),
            spoken: RwSignal::new(None),
            over: RwSignal::new(false),
            asking: StoredValue::new_local(None),
            out: StoredValue::new(None),
            asked: true,
        }
    }

    fn there(world: World, view: ViewSpec) -> Self {
        let ask = Ask::Request {
            request: view.request.clone(),
        };
        let mut body = Self::new(world, ask.into());
        body.asked = false;
        body.over.set(true);
        body.spoken.set(view.words.as_deref().map(Spoken::from));
        body.state.set(State::There(Arc::new(view)));
        body
    }

    /// The question, letter by letter as it was typed or offered. Something that was opened
    /// once and kept has none.
    fn question(&self) -> Option<String> {
        let opened = |state: &State| matches!(state, State::There(view) if said::is_opened(view));
        if !self.asked && self.state.with_untracked(opened) {
            return None;
        }
        self.asks.with_value(|asks| match asks {
            Asks::Service(
                Ask::Request { request }
                | Ask::Drill {
                    target: DrillTarget::Ask { request },
                },
            ) => Some(request.clone()),
            Asks::Service(_) => None,
            Asks::Reader(asked) => Some(asked.question.clone()),
        })
    }

    pub fn size(&self) -> Size {
        let width = self.state.try_with_untracked(|state| self.width(state));
        Size {
            w: width.unwrap_or(NARROW),
            h: 0.0,
        }
    }

    /// A question to a project keeps the place it was read at, even if nothing came of it.
    fn width(&self, state: &State) -> f64 {
        let reads = || self.asks.with_value(|asks| matches!(asks, Asks::Reader(_)));
        let width = match state {
            State::Nothing(_) if reads() => room::WIDE,
            state => state.width(),
        };
        room::within(self.most, width)
    }

    /// Asks. `arrived` runs once there is something to see: an answer, or a word about why
    /// there is none.
    fn begin(self, world: World, locally: bool, arrived: impl FnOnce() + 'static) {
        self.stop();
        let ask = match self.asks.get_value() {
            Asks::Service(ask) => ask,
            Asks::Reader(asked) => return project::begin(self, world, asked, arrived),
        };
        let composer = if locally {
            Composer::Local
        } else {
            untrack(|| connect::composer(world))
        };
        self.composer.set_value(composer);
        let has_model = matches!(composer, Composer::Model(_));
        let locally = !has_model;
        let request = AskRequest {
            memory: memory::context(world, &ask),
            ask,
            utc_offset_min: world.shell.offset_min,
            compose_locally: locally,
            beside: None,
        };
        let Ok(controller) = AbortController::new() else {
            self.state.set(State::Nothing(live::not_started()));
            return arrived();
        };
        let signal = controller.signal();
        self.asking.set_value(Some(controller));
        self.over.set(false);
        // Whoever only wants the words once more keeps the answer in sight.
        let stands = self.state.with_untracked(|state| match state {
            State::There(view) => view.words.is_some().then(|| view.clone()),
            _ => None,
        });
        match &stands {
            Some(_) => self.say(|spoken| *spoken = Spoken::again(&spoken.words)),
            None => self.state.set(State::Asking {
                stage: Stage::Listening,
                locally,
            }),
        }
        self.out.set_value(Some(Out::new(world)));
        spawn_local(async move {
            let mut arrived = Some(arrived);
            let mut show = |state| {
                self.state.set(state);
                if let Some(arrived) = arrived.take() {
                    arrived();
                }
            };
            let heard = |heard| match heard {
                _ if signal.aborted() => {}
                Heard::Stage(_) if stands.is_some() => {}
                Heard::Stage(stage) => self.state.set(State::Asking { stage, locally }),
                Heard::View(view) => {
                    self.spoken.set(view.words.as_deref().map(Spoken::from));
                    if !stands.as_ref().is_some_and(|old| words::same(old, &view)) {
                        show(State::There(view));
                    }
                }
                Heard::Words(words, reason) => {
                    self.say(|spoken| *spoken = Spoken { words, reason })
                }
            };
            let answer = live::answer(&request, &signal, has_model, heard).await;
            if signal.aborted() {
                return;
            }
            self.asking.set_value(None);
            self.out.set_value(None);
            memory::came(world, self.asking, &request, &answer);
            match answer {
                Answer::View(..) => {}
                Answer::Notice(notice, _) if stands.is_some() => {
                    self.say(|spoken| spoken.stop(notice));
                }
                Answer::Notice(notice, _) => show(State::Nothing(notice)),
            }
            self.over.set(true);
        });
    }

    fn say(self, change: impl FnOnce(&mut Spoken)) {
        self.spoken.update(|spoken| {
            if let Some(spoken) = spoken {
                change(spoken);
            }
        });
    }

    /// Everything that was said, for whoever keeps the answer.
    fn words(&self) -> Option<Words> {
        let spoken = self.spoken.get_untracked()?;
        let mut words = spoken.words;
        if !self.over.get_untracked() {
            words.stopped = Some("The answer was kept before it was finished.".into());
        }
        Some(words)
    }

    fn stop(self) {
        if let Some(asking) = self.asking.try_update_value(Option::take).flatten() {
            asking.abort();
        }
        self.out.try_set_value(None);
    }

    pub fn draw(self, world: World, thing: Thing) -> AnyView {
        let shell = world.shell;
        let clock = Signal::derive(move || Clock {
            now_ms: shell.now_ms.get(),
            offset_min: shell.offset_min,
        });
        provide_context(Here {
            world,
            thing,
            clock,
        });
        self.attend(world, thing);
        on_cleanup(move || {
            self.stop();
            self.leave(world);
            self.state
                .try_update_untracked(|state| *state = State::Gone);
        });
        Effect::new(move || self.settle(thing));
        let phase = Memo::new(move |_| {
            self.state.with(|state| match state {
                State::Asking { .. } => 0,
                State::Reading(_) => 1,
                State::Nothing(_) => 2,
                State::There(_) => 3,
                State::Gone => 4,
            })
        });
        Effect::new(move |was: Option<u8>| {
            let now = phase.get();
            if was.is_some_and(|was| was != now) && loses_focus(world, thing) {
                focus::to_field(world, thing, WHOLE.into());
            }
            now
        });
        // Another answer to the same question takes the place of the first.
        let shown = Memo::new(move |_| {
            self.state.with(|state| match state {
                State::There(view) => Some(Arc::as_ptr(view) as usize),
                _ => None,
            })
        });
        let contents = move || {
            // Read, and not only tracked: a memo nobody reads doesn't listen to anything.
            let _ = (phase.get(), shown.get());
            match self.state.get_untracked() {
                State::Asking { .. } => view! { <waiting::Asking body=self /> }.into_any(),
                State::Reading(_) => view! { <reading::Reading body=self /> }.into_any(),
                State::Nothing(notice) if notice.reason == NoticeReason::Memory => {
                    let from = memory::cited(world, self.asking);
                    view! { <recalled::Recalled body=self notice from /> }.into_any()
                }
                State::Nothing(notice) => {
                    view! { <waiting::Nothing body=self notice /> }.into_any()
                }
                State::There(view) => {
                    let missing = match self.composer.get_value() {
                        Composer::Missing(id) => Some(id),
                        _ => None,
                    };
                    view! { <frame::Frame body=self view missing /> }.into_any()
                }
                State::Gone => ().into_any(),
            }
        };
        let told = move || self.state.with(State::line);
        let along = Along::new(world, thing);
        view! {
            <div
                class="w-answer-body"
                data-first
                data-field=WHOLE
                tabindex="-1"
                on:keydown=move |event| {
                    parts::enter(&event);
                    along.key(&event);
                }
                on:wheel=move |event| along.wheel(&event)
                on:focusin=move |event| along.focus(&event)
            >
                <p class="unseen" role="status">
                    {told}
                </p>
                {contents}
            </div>
        }
        .into_any()
    }

    /// The thing gets the width and the words of what is in it now.
    fn settle(self, thing: Thing) {
        // What is opened has its own name, and who answered a second question knows its words.
        let opened = self
            .asks
            .with_value(|asks| !matches!(asks, Asks::Service(Ask::Request { .. })));
        let (width, line, title) = self.state.with(|state| {
            let title = match state {
                State::There(view) if opened => Some(said::title(view)),
                _ => None,
            };
            (self.width(state), state.line(), title)
        });
        if thing.line.with_untracked(|was| *was != line) {
            thing.line.set(line);
        }
        if let Some(title) = title.filter(|title| thing.title.with_untracked(|was| was != title)) {
            thing.title.set(title);
        }
        if thing.slot.with_untracked(|slot| slot.rect.w != width) {
            // Without a height it is measured again, and finds a clear spot for its new size.
            thing.slot.update(|slot| {
                slot.rect.w = width;
                slot.rect.h = 0.0;
            });
        }
    }
}

/// Whether someone is at something in this answer that has just gone, or is about to.
fn loses_focus(world: World, thing: Thing) -> bool {
    let at = document().active_element();
    let gone = at.as_ref().is_none_or(|at| at.tag_name() == "BODY");
    let inside = at.is_some_and(|at| {
        focus::at_of(&at, world).thing == Some(thing.key)
            && matches!(at.closest(".w-answer-body"), Ok(Some(_)))
    });
    world.at.get_untracked().thing == Some(thing.key) && (gone || inside)
}
