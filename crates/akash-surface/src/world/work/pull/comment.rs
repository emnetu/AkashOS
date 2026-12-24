//! An answer for everybody at GitHub. It is private until somebody publishes it, and stays
//! with its pull request until then. The field for it takes the place of the one to ask in.

use std::collections::HashMap;

use akash_proto::{PlanPull, PullAction, PullPlan};
use leptos::{
    prelude::*,
    task::{spawn_local, tick},
};
use wasm_bindgen::JsCast;
use web_sys::{FocusOptions, HtmlElement, KeyboardEvent};

use super::{
    acts::{Does, reader},
    decide::PLAN,
    offer::Went,
    rows::Row,
};
use crate::world::{
    focus,
    keys::{self, Keys},
    state::{Key, World},
    work::{
        service,
        state::{Area, Work},
    },
};

const FIELD: &str = "w-work-comment";

/// A pull request, by the place of its project and its number.
type About = (Key, u64);

#[derive(Clone, Copy)]
pub struct Comments {
    /// Whose field is open. There is one in a window.
    about: RwSignal<Option<About>>,
    words: RwSignal<HashMap<About, String>>,
}

impl Comments {
    pub fn new() -> Self {
        Self {
            about: RwSignal::new(None),
            words: RwSignal::new(HashMap::new()),
        }
    }

    fn written(&self, about: &About) -> String {
        let words = self.words.with(|all| all.get(about).cloned());
        words.unwrap_or_default()
    }

    /// What was written in this project and isn't out yet.
    pub fn kept(&self, place: Key) -> Vec<(u64, String)> {
        let is_here = |(about, words): (&About, &String)| {
            let is_kept = about.0 == place && !words.trim().is_empty();
            is_kept.then(|| (about.1, words.clone()))
        };
        self.words
            .with(|all| all.iter().filter_map(is_here).collect())
    }

    pub fn put_back(&self, place: Key, kept: Vec<(u64, String)>) {
        let kept = kept.into_iter();
        let kept = kept.map(|(number, words)| ((place, number), words));
        self.words.update(|all| all.extend(kept));
    }

    /// Everybody can read it now.
    fn is_out(&self, about: About) {
        self.words.update(|all| {
            all.remove(&about);
        });
        if self.about.get_untracked() == Some(about) {
            self.about.set(None);
        }
    }
}

impl Work {
    /// Opens the field. What was written there before is still in it.
    pub fn comment_on(&self, number: u64) {
        self.area.comments.about.set(Some((self.place.key, number)));
        spawn_local(async {
            tick().await;
            let field = document().get_element_by_id(FIELD);
            if let Some(field) = field.and_then(|field| field.dyn_into::<HtmlElement>().ok()) {
                let still = FocusOptions::new();
                still.set_prevent_scroll(true);
                let _ = field.focus_with_options(&still);
            }
        });
    }

    pub fn is_published(&self, number: u64) {
        self.area.comments.is_out((self.place.key, number));
    }

    /// Whether somebody sees the field for it now. Nobody answers from far away, or while
    /// something else is in front.
    pub fn is_commented(&self, number: u64) -> bool {
        let (world, key) = (self.area.world, self.place.key);
        let is_here = world.near.get() && world.at.with(|at| at.place == Some(key));
        let is_it = |row: Row| row.pull.number == number;
        self.area.comments.about.get() == Some((key, number))
            && is_here
            && !world.asking.is_asked()
            && !self.is_covered()
            && self.pulls.at_hand().is_some_and(is_it)
    }

    /// The words are the person's own, so the press on them says yes to all there is.
    fn publish(&self, number: u64) {
        let (work, pulls) = (*self, self.pulls);
        let about = (self.place.key, number);
        let says = untrack(|| self.area.comments.written(&about));
        let is_idle = matches!(
            untrack(|| pulls.went(number, Does::Answer)),
            None | Some(Went::Refused(_))
        );
        let row = untrack(|| pulls.at_hand()).filter(|row| row.pull.number == number);
        let is_ready = is_idle && !says.trim().is_empty();
        let Some((row, project_id)) = row.zip(self.pull_project()).filter(|_| is_ready) else {
            return;
        };
        let head = row.pull.head;
        pulls.tell(number, Does::Answer, Some(Went::Sent));
        spawn_local(async move {
            let question = PlanPull {
                project_id,
                number,
                head: head.clone(),
                action: PullAction::Answer {
                    says: says.trim().to_owned(),
                },
            };
            let plan = service::ask::<PullPlan>(PLAN, &question, None).await;
            pulls.tell(number, Does::Answer, None);
            match plan {
                Ok(PullPlan {
                    stops: Some(why), ..
                }) => pulls.tell(number, Does::Answer, Some(Went::Refused(why))),
                Ok(plan) => work.say_yes(number, head, Does::Answer, plan.seen),
                Err(refused) => work.was_refused(number, Does::Answer, refused),
            }
        });
    }
}

#[component]
pub fn Comment() -> impl IntoView {
    let area = Area::of(World::expect());
    let at = Memo::new(move |_| {
        let (place, number) = area.comments.about.get()?;
        let mut works = area.works().into_iter();
        let work = works.find(|work| work.place.key == place)?;
        work.is_commented(number).then_some((place, number))
    });
    move || {
        let (place, number) = at.get()?;
        let mut works = area.works().into_iter();
        let work = works.find(|work| work.place.key == place)?;
        Some(view! { <Write work number /> })
    }
}

#[component]
fn Write(work: Work, number: u64) -> impl IntoView {
    let (world, pulls, comments) = (work.area.world, work.pulls, work.area.comments);
    let about = (work.place.key, number);
    let words = move || comments.written(&about);
    let to = Memo::new(move |_| {
        let chosen = pulls.chosen.get()?;
        reader(&chosen.pull).cloned()
    });
    let sample = move || world.sample_day.get().is_some();
    let whom = move || match to.get() {
        Some(name) if sample() => {
            view! { "To " <bdi>{name.0}</bdi> {format!(", about {number}")} }.into_any()
        }
        None if sample() => format!("About {number}").into_any(),
        Some(name) => {
            view! { "To " <bdi>{name.0}</bdi> {format!(", on GitHub, about {number}")} }.into_any()
        }
        None => format!("On GitHub, about {number}").into_any(),
    };
    let readers = move || match world.sample_day.get().is_some() {
        true => "Only in the sample. Nobody else can read it.",
        false => "Everybody there can read it.",
    };
    let went = Memo::new(move |_| pulls.went(number, Does::Answer));
    let is_busy = move || matches!(went.get(), Some(Went::Sent | Went::Slowly));
    let is_ready = move || !is_busy() && !words().trim().is_empty();
    let why = move || match went.get() {
        Some(Went::Refused(why)) => Some(why),
        _ => None,
    };
    let labels = move || {
        let mut labels = if sample() {
            ["Answer", "Answering …"]
        } else {
            ["Publish", "Publishing …"]
        };
        if is_busy() {
            labels.reverse();
        }
        labels
    };
    let back = move || {
        comments.about.set(None);
        focus::go_on(world);
    };
    let press = move |key: KeyboardEvent| {
        let is_back = keys::pressed("Esc", &key);
        if key.is_composing() || !(is_back || keys::pressed("Ctrl Enter", &key)) {
            return;
        }
        key.prevent_default();
        match key.is_trusted() && !key.repeat() {
            true if is_back => back(),
            true => work.publish(number),
            false => {}
        }
    };
    view! {
        <section
            class="w-work-comment"
            aria-label=move || if sample() { "Answer in sample" } else { "Answer on GitHub" }
            data-keys="own"
            on:keydown=press
        >
            <p>
                <strong>{whom}</strong>
                <small>{readers}</small>
            </p>
            <textarea
                id=FIELD
                class="field"
                rows="2"
                aria-label="Your answer"
                prop:value=words
                readonly=is_busy
                on:input=move |event| {
                    let text = event_target_value(&event);
                    comments.words.update(|all| {
                        all.insert(about, text);
                    });
                }
            ></textarea>
            <button
                class="primary"
                aria-disabled=move || (!is_ready()).then_some("true")
                aria-busy=move || is_busy().then_some("true")
                aria-keyshortcuts=keys::spoken("Ctrl Enter")
                on:click=move |press| {
                    if press.is_trusted() && press.detail() < 2 {
                        work.publish(number);
                    }
                }
            >
                <span class="w-work-does" data-other=move || labels()[1]>
                    {move || labels()[0]}
                </span>
                <Keys of="Ctrl Enter" />
            </button>
            <button class="link" on:click=move |_| back()>
                "Back"
                <Keys of="Esc" />
            </button>
            <p role="alert">{why}</p>
        </section>
    }
}
