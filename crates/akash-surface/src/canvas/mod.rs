//! Generated views: arriving, moving, staying and leaving.

use std::{collections::HashMap, sync::Arc};

use akash_proto::{
    Acted, Ask, Item, ItemId, Notice, NoticeReason, Placement, PlacementContent, ViewSpec,
};
use leptos::{ev, html, prelude::*};
use wasm_bindgen_futures::spawn_local;

use crate::{
    live,
    motion::{Cue, Motion, Rect},
    shell::{Phase, Shell},
};
use cards::{Desk, format::Clock};
use edge::{Edge, EdgePins};
use stage::{Lesson, Mounted, NoticeSheet};

pub mod cards;
mod edge;
pub mod frame;
mod grip;
mod stage;

#[derive(Clone)]
struct Sheet {
    id: String,
    view: Arc<ViewSpec>,
    place: Option<Place>,
    from: Option<Rect>,
}

#[derive(Clone, Copy, PartialEq)]
struct Place {
    x: f64,
    y: f64,
    width: f64,
    z: i32,
}

#[derive(Clone, Copy)]
pub struct Canvas {
    motion: Motion,
    wall: NodeRef<html::Main>,
    sheets: RwSignal<Vec<Sheet>>,
    history: RwSignal<Vec<Sheet>>,
    notice: RwSignal<Option<(Notice, Option<live::Retry>)>>,
    saving: RwSignal<Option<String>>,
    lesson: RwSignal<Lesson>,
    raised: RwSignal<Option<String>>,
    edge: RwSignal<Edge>,
    latest: RwSignal<HashMap<ItemId, Item>>,
}

impl Canvas {
    pub fn new(motion: Motion) -> Self {
        Self {
            motion,
            wall: NodeRef::new(),
            sheets: RwSignal::new(Vec::new()),
            history: RwSignal::new(Vec::new()),
            notice: RwSignal::new(None),
            saving: RwSignal::new(None),
            lesson: RwSignal::new(Lesson::Quiet),
            raised: RwSignal::new(None),
            edge: RwSignal::new(Edge::default()),
            latest: RwSignal::new(HashMap::new()),
        }
    }

    pub fn introduce(&self) {
        self.lesson.set(Lesson::Pin);
    }

    /// Only views checked at the live boundary reach the wall. A drill can
    /// retrace its steps without asking for a different answer on the way back.
    pub fn present(&self, view: ViewSpec, from: Option<Rect>) {
        self.notice.set(None);
        if from.is_none() {
            self.history.set(Vec::new());
        }
        if self.sheets.with_untracked(|all| !all.is_empty())
            && (from.is_none() || self.lesson.get_untracked() != Lesson::Pin)
        {
            self.lesson.set(Lesson::Quiet);
        }
        self.sheets.update(|sheets| {
            if let Some(i) = sheets.iter().position(|s| s.place.is_none()) {
                let previous = sheets.remove(i);
                if from.is_some() {
                    self.history.update(|stack| stack.push(previous));
                }
            }
            sheets.push(Sheet {
                id: view.id.clone(),
                view: Arc::new(view),
                place: None,
                from,
            });
        });
    }

    pub fn decline(&self, notice: Notice, retry: Option<live::Retry>) {
        self.notice.set(Some((notice, retry)));
        self.motion.home_changed.notify();
    }

    pub(crate) fn trouble(&self, title: &str, detail: String) {
        self.decline(
            Notice {
                reason: NoticeReason::Internal,
                title: title.into(),
                detail,
                can_compose_locally: false,
                next: None,
            },
            None,
        );
    }

    pub fn restore(&self, placements: Vec<Placement>) {
        self.sheets.set(
            placements
                .into_iter()
                .filter_map(|p| {
                    // Live things stay with the service until the canvas can draw them.
                    let PlacementContent::View { view } = p.content else {
                        return None;
                    };
                    Some(Sheet {
                        id: p.id,
                        view: Arc::new(view),
                        place: Some(Place {
                            x: p.x,
                            y: p.y,
                            width: p.width,
                            z: p.z,
                        }),
                        from: None,
                    })
                })
                .collect(),
        );
    }

    fn back(&self, from: Option<Rect>) {
        if let Some(Some(mut previous)) = self.history.try_update(Vec::pop) {
            previous.from = from;
            self.motion.cue(Cue::Stir { from });
            self.sheets.update(|sheets| {
                sheets.retain(|s| s.place.is_some());
                sheets.push(previous);
            });
        } else {
            self.dismiss();
        }
    }

    fn dismiss(self) {
        let Some(wall) = self.wall.get_untracked() else {
            return;
        };
        let Ok(Some(root)) = wall.query_selector(".hanging:not([data-kept], [data-releasing])")
        else {
            return;
        };
        let Some(id) = root.get_attribute("data-key") else {
            return;
        };
        if self.saving.with_untracked(|key| key.as_ref() == Some(&id)) {
            return;
        }
        self.lesson.set(Lesson::Quiet);
        self.history.set(Vec::new());
        let _ = root.set_attribute("inert", "");
        let duration = self.motion.release(&root);
        set_timeout(
            move || {
                self.sheets.update(|sheets| sheets.retain(|s| s.id != id));
                self.motion.home_changed.notify();
            },
            duration,
        );
    }

    async fn persist(self, id: String, place: Option<Place>, rect: Rect) {
        if self.saving.with_untracked(Option::is_some) {
            return;
        }
        let Some(mut sheet) = self
            .sheets
            .with_untracked(|all| all.iter().find(|s| s.id == id).cloned())
        else {
            return;
        };
        let was_pinned = sheet.place.is_some();
        self.saving.set(Some(id.clone()));
        let result = match place {
            Some(p) => {
                live::save(&Placement {
                    id: id.clone(),
                    x: p.x,
                    y: p.y,
                    width: p.width,
                    z: p.z,
                    content: PlacementContent::View {
                        view: (*sheet.view).clone(),
                    },
                })
                .await
            }
            None => live::forget(&id).await,
        };
        self.saving.set(None);
        if let Err(message) = result {
            self.trouble("The pin didn't change", message);
            return;
        }
        if place.is_some()
            && let Some(wall) = self.wall.get_untracked()
        {
            // A small sheet losing the space around its sketch must not yank the wall up.
            let _ = wall
                .style()
                .set_property("--rest", &format!("{}px", wall.scroll_top()));
        }
        sheet.place = place;
        self.raised.set(None);
        self.sheets.update(|all| {
            if place.is_none() {
                all.retain(|s| s.place.is_some());
            }
            if let Some(current) = all.iter_mut().find(|s| s.id == id) {
                current.place = place;
            } else {
                all.push(sheet);
            }
            all.sort_by_key(|s| s.place.map_or(i32::MAX, |p| p.z));
        });
        self.lesson
            .update(|lesson| *lesson = lesson.after(was_pinned, place.is_some()));
        if was_pinned != place.is_some() {
            self.history.set(Vec::new());
            self.motion.cue(if was_pinned {
                Cue::Lift { rect }
            } else {
                Cue::Set { rect }
            });
        }
    }
}

#[component]
pub fn CanvasLayer() -> impl IntoView {
    let shell = Shell::expect();
    let canvas = shell.canvas;
    provide_context(Desk {
        clock: Signal::derive(move || Clock {
            now_ms: shell.now_ms.get(),
            offset_min: shell.offset_min,
        }),
        open: Callback::new(move |(target, rect)| {
            live::ask(shell, Ask::Drill { target }, Some(rect))
        }),
        act: Callback::new(move |(id, action)| {
            spawn_local(async move {
                match live::act(id, action).await {
                    Ok(Acted { item, .. }) => canvas.latest.update(|all| {
                        all.insert(item.id.clone(), item);
                    }),
                    Err(error) => canvas.trouble("This item didn't change", error),
                }
            });
        }),
        latest: canvas.latest,
    });
    let keys = window_event_listener(ev::keydown, move |e| {
        if e.key() != "Escape"
            || e.default_prevented()
            || e.is_composing()
            || shell.launcher.get_untracked()
            || shell.preferences.get_untracked()
            || matches!(shell.phase.get_untracked(), Phase::Thinking(_))
        {
            return;
        }
        if canvas.notice.with_untracked(Option::is_some) {
            e.prevent_default();
            canvas.notice.set(None);
            canvas.motion.home_changed.notify();
        } else if canvas
            .sheets
            .with_untracked(|all| all.iter().any(|s| s.place.is_none()))
        {
            e.prevent_default();
            canvas.back(None);
        }
    });
    on_cleanup(move || keys.remove());

    view! {
        <Show when=move || shell.booted.get() && shell.settings.with(|s| s.onboarded)>
            <main class="canvas" data-testid="canvas" node_ref=canvas.wall
                on:scroll=move |_| canvas.measure_edge()
                class:awaiting=move || matches!(shell.phase.get(), Phase::Thinking(_))>
                <For each=move || canvas.sheets.get() key=|s| s.id.clone()
                    children=move |sheet| view! { <Mounted sheet /> } />
                <EdgePins />
                {move || canvas.notice.get().map(|(notice, retry)| view! { <NoticeSheet notice retry /> })}
            </main>
        </Show>
    }
}
