//! What comes of a question. It stands beside what it is about, like anything that was
//! opened, and stays in the world once somebody keeps it.
//!
//! | File | What it is |
//! | --- | --- |
//! | `question` | asking, and where the answer stands |
//! | `frame` | one answer: its sentence, its pieces, and where it came from |
//! | `said`, `room` | what stands above and below the pieces, and how much room it all takes |
//! | `way` | what leads on from it |
//! | `proof` | an answer from what AkashOS keeps itself: its sentence and its records |
//! | `mail`, `note`, `numbers`, `pictures`, `tasks` | the pieces, one file for each kind of thing |
//! | `rows` | anything as a table, for what has no piece of its own |
//! | `parts` | what the pieces are drawn with |
//! | `waiting` | before there is an answer, and when there is none |
//! | `recalled` | what a memory answers |
//! | `words` | what a model says about an answer that is there already |
//! | `project`, `whom` | a question that somebody reads a project for, and who that is |
//! | `reading`, `attend` | how far they are, and whether somebody waits for it here |
//! | `kept` | answers that stand in the world again the next time |
//! | `along`, `slide` | reading an answer that is taller than the window |

mod along;
mod attend;
mod frame;
mod kept;
mod mail;
mod note;
mod numbers;
mod parts;
mod pictures;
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
    Ask, AskRequest, Item, ItemId, Notice, NoticeReason, RunId, Stage, ViewSpec, Words,
};
use akash_space::Size;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::AbortController;

use super::{
    focus, memory,
    state::{Key, Thing, World},
    system::connect::{self, Composer},
};
use crate::{
    canvas::cards::format::Clock,
    live::{self, Answer, Step},
};
use along::Along;
pub use kept::{on_desk, restore};
pub use project::{follow, needs};
pub use question::{found, offer, related, run};
use way::{Drill, Here, Way};

/// How wide it is when there is no answer.
const NARROW: f64 = 460.0;
/// The name of the whole of it, and of everything in it that goes once the answer comes.
/// Whoever pressed that finds themselves in the answer, and not nowhere.
const WHOLE: &str = "answer";

/// What all answers in the window share.
#[derive(Clone, Copy)]
pub struct Answers {
    /// Items changed since the answers with them were made, so that all of them agree.
    latest: RwSignal<HashMap<ItemId, Item>>,
    /// What was asked and doesn't stand in the world yet.
    coming: StoredValue<Vec<String>>,
    asked: StoredValue<u32>,
    /// Whose answers somebody stands in front of, or waits for right there.
    attended: RwSignal<Vec<(Key, RunId)>>,
}

impl Answers {
    pub fn new() -> Self {
        Self {
            latest: RwSignal::new(HashMap::new()),
            coming: StoredValue::new(Vec::new()),
            asked: StoredValue::new(0),
            attended: RwSignal::new(Vec::new()),
        }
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
            Self::Nothing(notice) if notice.reason == NoticeReason::Memory => room::SENTENCE,
            Self::Nothing(_) | Self::Gone => NARROW,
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
    /// What a model says about it, apart from it: the answer isn't drawn again for that.
    words: RwSignal<Option<Words>>,
    asking: StoredValue<Option<AbortController>, LocalStorage>,
}

impl Body {
    fn new(world: World, asks: Asks) -> Self {
        Self {
            most: world.widest().max(NARROW),
            asks: StoredValue::new(asks),
            composer: StoredValue::new(Composer::Local),
            state: RwSignal::new(State::Asking {
                stage: Stage::Listening,
                locally: false,
            }),
            words: RwSignal::new(None),
            asking: StoredValue::new_local(None),
        }
    }

    fn there(world: World, view: ViewSpec) -> Self {
        let ask = Ask::Request {
            request: view.request.clone(),
        };
        let body = Self::new(world, ask.into());
        body.words.set(view.words.as_deref().cloned());
        body.state.set(State::There(Arc::new(view)));
        body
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
        width.min(self.most)
    }

    /// Asks. `arrived` runs once there is an answer, or a word about why there is none.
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
        self.state.set(State::Asking {
            stage: Stage::Listening,
            locally,
        });
        spawn_local(async move {
            let mut arrived = Some(arrived);
            let step = |step| {
                if signal.aborted() {
                    return;
                }
                match step {
                    Step::Stage(stage) => self.state.set(State::Asking { stage, locally }),
                    Step::View(view) if akash_cards::check_view(&view).is_ok() => {
                        self.words.set(view.words.as_deref().cloned());
                        self.state.set(State::There(Arc::new(view)));
                        if let Some(arrived) = arrived.take() {
                            arrived();
                        }
                    }
                    Step::View(_) => {}
                    Step::Said { model, sentence } => self.words.update(|words| {
                        if let Some(words) = words {
                            words.model = model;
                            words.sentences.push(sentence);
                        }
                    }),
                    Step::Stopped(notice) => self.stopped(notice.detail),
                }
            };
            let answer = live::answer(&request, &signal, has_model, step).await;
            if signal.aborted() {
                return;
            }
            self.asking.set_value(None);
            memory::came(world, self.asking, &request, &answer);
            // It has been standing there since it came.
            let Some(arrived) = arrived else {
                if let Answer::View(ViewSpec { words, .. }, _) = answer
                    && let Some(why) = words.and_then(|words| words.stopped)
                {
                    self.stopped(why);
                }
                return;
            };
            self.state.set(match answer {
                Answer::View(view, _) => State::There(Arc::new(view)),
                Answer::Notice(notice, _) => State::Nothing(notice),
            });
            arrived();
        });
    }

    /// Nobody says more about it. What is there stays.
    fn stopped(self, why: String) {
        self.words.update(|words| {
            if let Some(words) = words {
                words.stopped = Some(why);
            }
        });
    }

    fn stop(self) {
        if let Some(asking) = self.asking.try_update_value(Option::take).flatten() {
            asking.abort();
        }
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
        // Someone who waited sees it come. What was there before just stands there.
        let waited = StoredValue::new(false);
        let contents = move || {
            // Read, and not only tracked: a memo nobody reads doesn't listen to anything.
            waited.update_value(|waited| *waited |= phase.get() < 2);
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
                    view! {
                        <frame::Frame view fresh=waited.get_value() missing words=self.words>
                            {memory::cited(world, self.asking)}
                        </frame::Frame>
                    }
                    .into_any()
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
