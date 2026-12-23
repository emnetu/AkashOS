//! What comes of a question. It stands beside what it is about, like anything that was
//! opened, and stays in the world once somebody keeps it.
//!
//! | File | What it is |
//! | --- | --- |
//! | `frame` | one answer: its sentence, its pieces, and where it came from |
//! | `mail`, `note` | the pieces, one file for each kind of thing |
//! | `rows` | anything as a table, for what has no piece of its own |
//! | `parts` | what the pieces are drawn with |
//! | `waiting` | before there is an answer, and when there is none |
//! | `kept` | answers that stand in the world again the next time |

mod frame;
mod kept;
mod mail;
mod note;
mod parts;
mod rows;
mod waiting;

use std::{collections::HashMap, sync::Arc, time::Duration};

use akash_proto::{
    Ask, AskRequest, Deed, DrillTarget, Item, ItemAction, ItemId, Notice, Offer, ProviderId, Stage,
    ViewSpec,
};
use akash_space::Size;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::AbortController;

use super::{
    areas,
    ask::words::Words,
    state::{Key, New, Place, Thing, World},
};
use crate::{
    canvas::cards::format::{Clock, capital, typeset},
    live::{self, Answer},
};
pub use kept::{kept_in, restore};

/// What is put together on this computer is nearly always faster than this. So an answer
/// appears where it stays, and only a slow one is waited for in the world.
const SOON: Duration = Duration::from_millis(150);
/// How wide it is while there is no answer.
const NARROW: f64 = 460.0;

/// What all answers in the window share.
#[derive(Clone, Copy)]
pub struct Answers {
    /// Items changed since the answers with them were made, so that all of them agree.
    latest: RwSignal<HashMap<ItemId, Item>>,
    /// What was asked and doesn't stand in the world yet.
    coming: StoredValue<Vec<String>>,
    asked: StoredValue<u32>,
}

impl Answers {
    pub fn new() -> Self {
        Self {
            latest: RwSignal::new(HashMap::new()),
            coming: StoredValue::new(Vec::new()),
            asked: StoredValue::new(0),
        }
    }
}

#[derive(Clone)]
enum State {
    Asking {
        stage: Stage,
        locally: bool,
    },
    Nothing(Notice),
    There(Arc<ViewSpec>),
    /// It was closed. The answer can be large, so it isn't held on to.
    Gone,
}

impl State {
    fn width(&self) -> f64 {
        match self {
            Self::There(view) => frame::width(view),
            _ => NARROW,
        }
    }

    /// What it says from far away.
    fn line(&self) -> String {
        match self {
            Self::Asking { .. } => "Asking\u{2026}".into(),
            Self::Nothing(notice) => notice.title.clone(),
            Self::There(view) => frame::line(view),
            Self::Gone => String::new(),
        }
    }
}

/// A question, and what came of it.
#[derive(Clone, Copy)]
pub struct Body {
    ask: StoredValue<Ask>,
    state: RwSignal<State>,
    asking: StoredValue<Option<AbortController>, LocalStorage>,
}

impl Body {
    fn new(ask: Ask) -> Self {
        Self {
            ask: StoredValue::new(ask),
            state: RwSignal::new(State::Asking {
                stage: Stage::Listening,
                locally: false,
            }),
            asking: StoredValue::new_local(None),
        }
    }

    fn there(view: ViewSpec) -> Self {
        let body = Self::new(Ask::Request {
            request: view.request.clone(),
        });
        body.state.set(State::There(Arc::new(view)));
        body
    }

    pub fn size(&self) -> Size {
        Size {
            w: self
                .state
                .try_with_untracked(State::width)
                .unwrap_or(NARROW),
            h: 0.0,
        }
    }

    /// Asks. `arrived` runs once there is an answer, or a word about why there is none.
    fn begin(self, world: World, locally: bool, arrived: impl FnOnce() + 'static) {
        self.stop();
        let request = AskRequest {
            ask: self.ask.get_value(),
            utc_offset_min: world.shell.offset_min,
            compose_locally: locally,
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
        let has_model = world
            .shell
            .settings
            .with_untracked(|settings| settings.provider.is_some());
        spawn_local(async move {
            let stage = |stage| {
                if !signal.aborted() {
                    self.state.set(State::Asking { stage, locally });
                }
            };
            let answer = live::answer(&request, &signal, has_model, stage).await;
            if signal.aborted() {
                return;
            }
            self.asking.set_value(None);
            self.state.set(match answer {
                Answer::View(view) => State::There(Arc::new(view)),
                Answer::Notice(notice) => State::Nothing(notice),
            });
            arrived();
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
        on_cleanup(move || {
            self.stop();
            self.state
                .try_update_untracked(|state| *state = State::Gone);
        });
        Effect::new(move || self.settle(thing));
        let phase = Memo::new(move |_| {
            self.state.with(|state| match state {
                State::Asking { .. } => 0,
                State::Nothing(_) => 1,
                State::There(_) => 2,
                State::Gone => 3,
            })
        });
        let contents = move || {
            phase.track();
            match self.state.get_untracked() {
                State::Asking { .. } => view! { <waiting::Asking body=self /> }.into_any(),
                State::Nothing(notice) => {
                    view! { <waiting::Nothing body=self notice /> }.into_any()
                }
                State::There(view) => view! { <frame::Frame view /> }.into_any(),
                State::Gone => ().into_any(),
            }
        };
        let told = move || self.state.with(State::line);
        view! {
            <div class="w-answer">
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
        let opened = self.ask.with_value(|ask| matches!(ask, Ask::Drill { .. }));
        let (width, line, title) = self.state.with(|state| {
            let title = match state {
                State::There(view) if opened => Some(frame::title(view)),
                _ => None,
            };
            (state.width(), state.line(), title)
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

/// Where something in an answer leads. It opens beside the answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    to: DrillTarget,
    title: String,
}

impl Way {
    pub fn item(item: &Item) -> Self {
        Self {
            to: DrillTarget::from(&item.id),
            title: typeset(&item.title),
        }
    }

    pub fn related(item: &Item) -> Self {
        Self {
            to: DrillTarget::Related {
                id: item.id.clone(),
            },
            title: format!("What goes with {}", typeset(&item.title)),
        }
    }

    pub fn ask(request: &str) -> Self {
        Self {
            to: DrillTarget::Ask {
                request: request.to_owned(),
            },
            title: capital(&typeset(request)),
        }
    }

    /// What kind of way it is, and to which item, for whoever tests the window.
    pub fn named(&self) -> (&'static str, Option<String>) {
        match &self.to {
            DrillTarget::Item { id } => ("item", Some(id.to_string())),
            DrillTarget::Related { id } => ("related", Some(id.to_string())),
            DrillTarget::Ask { .. } => ("ask", None),
        }
    }
}

/// What the pieces of an answer share.
#[derive(Clone, Copy)]
pub struct Here {
    world: World,
    thing: Thing,
    clock: Signal<Clock>,
}

impl Here {
    pub fn expect() -> Self {
        expect_context()
    }

    /// An item as it is now. It may have changed since the answer was made.
    pub fn now(&self, item: &Item) -> Item {
        let changed = self.world.answers.latest.with(|latest| {
            let latest = latest.get(&item.id)?;
            (latest.updated_ms >= item.updated_ms).then(|| latest.clone())
        });
        changed.unwrap_or_else(|| item.clone())
    }

    pub fn follow(&self, way: Way) {
        let Way { to, title } = way;
        let key = self.thing.key;
        let id = match &to {
            DrillTarget::Item { id } => format!("item-{id}"),
            DrillTarget::Related { id } => format!("with-{id}"),
            DrillTarget::Ask { request } => format!("ask-{key}-{request}"),
        };
        Question {
            id,
            title,
            ask: Ask::Drill { target: to },
            about: Some(key),
            place: None,
        }
        .put(self.world);
    }

    pub fn act(&self, item: &Item, action: ItemAction) {
        act(self.world, item.id.clone(), action);
    }
}

/// What leads on in an answer.
#[component]
pub fn Drill(
    way: Way,
    #[prop(default = "link")] class: &'static str,
    /// What it says without the words around it.
    #[prop(optional, into)]
    label: Option<String>,
    children: Children,
) -> impl IntoView {
    let here = Here::expect();
    let (kind, target) = way.named();
    view! {
        <button
            type="button"
            class=class
            data-testid="drill"
            data-to=kind
            data-item-id=target
            aria-label=label
            on:click=move |_| here.follow(way.clone())
        >
            {children()}
        </button>
    }
}

/// Something asked, and where its answer is to stand.
struct Question {
    id: String,
    title: String,
    ask: Ask,
    about: Option<Key>,
    place: Option<Place>,
}

impl Question {
    /// Asks, and opens the answer. What is open already is gone to instead.
    fn put(self, world: World) {
        let Self {
            id,
            title,
            ask,
            about,
            place,
        } = self;
        let open = world.loose.with_untracked(|loose| {
            let mut loose = loose.iter();
            loose.find(|it| it.id.with_value(|own| *own == id)).copied()
        });
        if let Some(thing) = open {
            let new = New {
                id,
                title,
                line: String::new(),
                body: thing.body.get_value(),
            };
            world.open(new, None);
            return;
        }
        let coming = world.answers.coming;
        if coming.with_value(|coming| coming.contains(&id)) {
            return;
        }
        coming.update_value(|coming| coming.push(id.clone()));
        let body = world.lasting(|| Body::new(ask));
        // Whichever is first: the answer, or the time one waits without a word.
        let stand = move || {
            let first = coming.try_update_value(|coming| {
                let count = coming.len();
                coming.retain(|other| *other != id);
                coming.len() < count
            });
            if first != Some(true) {
                return;
            }
            let new = New {
                id: id.clone(),
                title: title.clone(),
                line: String::new(),
                body: areas::Body::Answer(body),
            };
            match place {
                Some(place) => world.open_in(place, new, about),
                None => world.open(new, about),
            };
        };
        let later = stand.clone();
        body.begin(world, false, stand);
        set_timeout(later, SOON);
    }
}

/// Carries out a deed that asks for something or changes an item.
pub fn run(world: World, deed: Deed) -> Option<Deed> {
    match deed {
        Deed::Ask { request } => ask(world, request),
        Deed::ShowItem { id } => Question {
            id: format!("item-{id}"),
            title: "Opening\u{2026}".into(),
            ask: Ask::Drill {
                target: DrillTarget::Item { id },
            },
            about: None,
            place: None,
        }
        .put(world),
        Deed::ActOnItem { id, action } => act(world, id, action),
        deed => return Some(deed),
    }
    None
}

/// The answer stands in the project that the question names, or else beside what someone is
/// at.
fn ask(world: World, request: String) {
    let number = world.answers.asked.try_update_value(|asked| {
        *asked += 1;
        *asked
    });
    let here = world.here();
    let named = world.places.with_untracked(|places| {
        let named = places
            .iter()
            .filter(|place| !place.desk && place.name.with_untracked(|name| names(&request, name)));
        // "akash-kernel" is meant by its own name, and not as "akash".
        named
            .max_by_key(|place| place.name.with_untracked(String::len))
            .copied()
    });
    let named = named.filter(|named| Some(*named) != here);
    Question {
        id: format!("ask-{}", number.unwrap_or_default()),
        title: capital(&typeset(&request)),
        ask: Ask::Request { request },
        about: match named {
            Some(_) => None,
            None => world.at.get_untracked().thing,
        },
        place: named.or(here).or_else(|| world.desk()),
    }
    .put(world);
}

/// Whether a question names a project: all the words of its name, one after the other.
fn names(request: &str, name: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let (request, name) = (words(request), words(name));
    !name.is_empty() && request.windows(name.len()).any(|words| words == name)
}

/// Whatever is typed can also be asked.
pub fn offer(world: World, words: &Words) -> Option<Offer> {
    if words.is_empty() {
        return None;
    }
    let effect = match world.shell.settings.with(|settings| settings.provider) {
        Some(provider) => format!("{} answers", name(provider)),
        None => "Answered on this computer, without a model".into(),
    };
    Some(Offer {
        label: "Ask".into(),
        effect,
        way_back: true,
        deed: Deed::Ask {
            request: words.text.clone(),
        },
    })
}

/// Ticks something off or marks it as read. Every answer that shows it knows at once.
fn act(world: World, id: ItemId, action: ItemAction) {
    spawn_local(async move {
        let item = match live::act(id.clone(), action).await {
            Ok(item) => item,
            Err(error) => return world.trouble(error),
        };
        let (what, back) = match action {
            ItemAction::SetDone { done } => (
                if done { "Done" } else { "Not done" },
                ItemAction::SetDone { done: !done },
            ),
            ItemAction::SetRead { read } => (
                if read { "Read" } else { "Unread" },
                ItemAction::SetRead { read: !read },
            ),
        };
        let said = format!("{what}: {}", typeset(&item.title));
        world.answers.latest.update(|latest| {
            latest.insert(id.clone(), item);
        });
        world.say(said, Some(Deed::ActOnItem { id, action: back }));
    });
}

fn name(provider: ProviderId) -> &'static str {
    match provider {
        ProviderId::Claude => "Claude",
        ProviderId::Gpt => "GPT",
        ProviderId::Copilot => "Copilot",
    }
}

#[cfg(test)]
mod tests {
    use super::names;

    #[test]
    fn a_project_is_named_by_all_its_words() {
        assert!(names("What changed in akash-kernel?", "akash-kernel"));
        assert!(names("is Paper Lanterns broken", "paper-lanterns"));
        assert!(!names("What changed in the kernel?", "akash-kernel"));
        assert!(!names("Which apps are open?", "app"));
        assert!(!names("What needs me?", ""));
    }
}
