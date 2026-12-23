//! `#lab`: every card in every state, drawn from the sample world. Not part of the
//! product. Add words to narrow it: `#lab/email/set/dark/tidal`.

use std::collections::HashMap;

use akash_proto::{Appearance, Item, ItemAction, ItemBody, ItemId, MotionPreference};
use gloo_net::http::Request;
use leptos::{prelude::*, task::spawn_local};

use crate::{
    canvas::{
        cards::{Desk, format::Clock},
        frame::Frame,
    },
    field::Wall,
    light,
    shell::Shell,
};

mod fixtures;

pub(crate) use fixtures::NOW;
use fixtures::{Entry, World};

#[component]
pub fn Lab() -> impl IntoView {
    let shell = Shell {
        offset_min: 0,
        ..Shell::new()
    };
    provide_context(shell);
    light::follow(shell);
    shell.now_ms.set(NOW);

    let hash = window().location().hash().unwrap_or_default();
    let words: Vec<String> = hash.split('/').skip(1).map(str::to_lowercase).collect();
    let has = |word: &str| words.iter().any(|w| w == word);
    let set = has("set");
    shell.settings.update(|s| {
        s.appearance = if has("dark") {
            Appearance::Dark
        } else {
            Appearance::Light
        };
        if let Some((id, _)) = light::THEMES.iter().find(|(id, _)| has(id)) {
            s.theme = (*id).into();
        }
        if has("calm") {
            s.motion = MotionPreference::Calm;
        }
    });
    let latest = RwSignal::new(HashMap::<ItemId, Item>::new());
    let world = RwSignal::new(None::<Vec<Entry>>);
    let act = move |(id, action): (ItemId, ItemAction)| {
        let known = latest.with_untracked(|latest| latest.get(&id).cloned());
        let planted = || {
            world.with_untracked(|world| {
                let items = world.iter().flatten().flat_map(|e| &e.view.cards);
                items
                    .flat_map(|card| &card.items)
                    .find(|i| i.id == id)
                    .cloned()
            })
        };
        let Some(mut item) = known.or_else(planted) else {
            return;
        };
        match (&mut item.body, action) {
            (ItemBody::Todo(todo), ItemAction::SetDone { done }) => todo.done = done,
            (ItemBody::Email(mail), ItemAction::SetRead { read }) => mail.unread = !read,
            _ => return,
        }
        latest.update(|latest| {
            latest.insert(id, item);
        });
    };
    provide_context(Desk {
        clock: Signal::derive(move || Clock {
            now_ms: shell.now_ms.get(),
            offset_min: 0,
        }),
        open: Callback::new(|_| {}),
        act: Callback::new(act),
        latest,
    });

    spawn_local(async move {
        let read = async {
            let answer = Request::get("/lab/world.json").send().await.ok()?;
            World::read(&answer.text().await.ok()?).ok()
        };
        world.set(read.await.as_ref().map(fixtures::all));
    });
    let words = StoredValue::new(words);
    let shown = move || {
        let all = world.get()?;
        let has = |word: &str| words.with_value(|words| words.iter().any(|w| w == word));
        let any = all.iter().any(|e| has(e.kind) || has(&e.view.id));
        Some(
            all.into_iter()
                .filter(|e| !any || has(e.kind) || has(&e.view.id))
                .map(|Entry { kind, name, view }| {
                    let pinned = RwSignal::new(set);
                    let id = view.id.clone();
                    view! {
                        <div class="lab-entry" id=id>
                            <p class="lab-label small">{format!("{kind}, {name}")}</p>
                            <Frame
                                spec=view
                                pinned
                                on_pin=Callback::new(move |()| pinned.update(|p| *p = !*p))
                                on_dismiss=Callback::new(|()| {})
                            />
                        </div>
                    }
                })
                .collect_view(),
        )
    };

    view! {
        <Wall />
        <main class="lab">{shown}</main>
    }
}
