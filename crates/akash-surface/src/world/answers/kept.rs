//! Answers that stand in the world again the next time.

use std::sync::Arc;

use akash_proto::{Deed, ItemId, Placement, PlacementContent, Record, RecordKind, ViewSpec};
use akash_space::{Point, Rect};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{
    Body, Here, State,
    parts::{Icon, Sign},
    room, said,
};
use crate::{
    live,
    world::{
        areas, focus, layout,
        state::{New, Place, Thing, World},
    },
};

/// What is kept here stands at a place of this world. The wall before it counted in its own
/// way, so what was pinned there goes to a clear spot at the desk.
const HERE: i32 = -1;
/// It was kept before the places of this world grew with the window.
const BEFORE: i32 = 0;

/// Puts everything that was kept back where it stood.
pub fn restore(world: World) {
    let kept = world
        .shell
        .kept
        .try_update_value(std::mem::take)
        .unwrap_or_default();
    if kept.is_empty() {
        return;
    }
    // The saved top edges are known together, regardless of the order of IDs.
    let tops: Vec<_> = kept
        .iter()
        .filter(|p| {
            p.z == HERE
                && p.width > 0.0
                && p.width <= room::WIDE
                && matches!(p.content, PlacementContent::View { .. })
        })
        .map(|p| Rect::new(p.x, p.y, p.width, 0.0))
        .collect();
    for placement in kept {
        let Placement {
            x,
            y,
            width,
            z,
            content,
            ..
        } = placement;
        let PlacementContent::View { view } = content else {
            continue;
        };
        let corner = match z {
            HERE => Some(Point { x, y }),
            BEFORE => Some(layout::from_before(Point { x, y })),
            _ => None,
        };
        let height = room::tall(&view);
        let new = New {
            id: format!("kept-{}", view.id),
            title: said::title(&view),
            line: said::line(&view),
            body: areas::Body::Answer(world.lasting(|| {
                let mut body = Body::there(world, view);
                if z == HERE && (super::NARROW..=room::WIDE).contains(&width) {
                    body.most = width;
                }
                body
            })),
        };
        world.stand_again(new, corner, height, &tops);
    }
}

/// The service hides deleted records only in the copy it gives the window. In a fresh
/// window the hidden record no longer has a link, so look for that link in the new copy too.
pub async fn refresh_kept(world: World, id: &ItemId) -> Result<(), live::Refused> {
    let opens = Deed::ShowItem { id: id.clone() };
    let links = |record: &Record| record.opens.as_ref() == Some(&opens);
    let hidden = |record: &Record| record.kind == RecordKind::Item && record.opens.is_none();
    let candidate = |thing: &Thing| {
        if !thing.kept.get_untracked() {
            return None;
        }
        let areas::Body::Answer(body) = thing.body.get_value() else {
            return None;
        };
        let State::There(view) = body.state.get_untracked() else {
            return None;
        };
        let records = &view.evidence.as_ref()?.records;
        let linked = records.iter().any(links);
        (linked || records.iter().any(hidden)).then_some((*thing, body, view, linked))
    };
    let kept = world
        .loose
        .with_untracked(|loose| loose.iter().filter_map(candidate).collect::<Vec<_>>());
    if kept.is_empty() {
        return Ok(());
    }
    let canvas: Vec<Placement> = live::get("/api/canvas").await?;
    for placement in canvas {
        let PlacementContent::View { view } = placement.content else {
            continue;
        };
        let Some(&(thing, body, ref old, linked)) =
            kept.iter().find(|(_, _, old, _)| old.id == view.id)
        else {
            continue;
        };
        let Some(proof) = &view.evidence else {
            continue;
        };
        if proof.records.iter().any(links) == linked
            || !thing.kept.get_untracked()
            || !matches!(body.state.get_untracked(), State::There(now) if Arc::ptr_eq(&now, old))
        {
            continue;
        }
        akash_cards::check_view(&view).map_err(|_| "This answer can't be shown.")?;
        let reading = document()
            .active_element()
            .is_some_and(|at| focus::at_of(&at, world).thing == Some(thing.key));
        if reading {
            focus::remember(world);
        }
        // Keep the same thing, its place and its question. Only the answer changes.
        body.state.set(State::There(Arc::new(view)));
        if !thing.filled.get_untracked() {
            // Before the first visit there's no effect watching the short form yet.
            body.settle(world, thing);
        }
        if reading {
            leptos::task::tick().await;
            if super::loses_focus(world, thing) {
                focus::into(world, thing);
            }
        }
    }
    Ok(())
}

/// What lies on the desk, as its card says it. Nothing while no answer stands there.
pub fn on_desk(world: World, desk: Place) -> Option<String> {
    // What somebody is at doesn't lie there. They have it in front of them.
    let at = world.at.get().thing;
    let (kept, open) = world.loose.with(|loose| {
        let answers = loose.iter().filter(|thing| {
            let is_answer = |body: &areas::Body| matches!(body, areas::Body::Answer(_));
            thing.place == Some(desk.key)
                && Some(thing.key) != at
                && thing.body.with_value(is_answer)
        });
        let (kept, open): (Vec<&Thing>, Vec<&Thing>) = answers.partition(|it| it.kept.get());
        (kept.len(), open.len())
    });
    match (kept, open) {
        (0, 0) => None,
        (0, 1) => Some("One open answer".to_owned()),
        (0, n) => Some(format!("{n} open answers")),
        (1, _) => Some("One answer you kept".to_owned()),
        (n, _) => Some(format!("{n} answers you kept")),
    }
}

#[component]
pub fn Keep(body: Body, view: Arc<ViewSpec>) -> impl IntoView {
    let Here { world, thing, .. } = Here::expect();
    let id = view.id.clone();
    let now = move || {
        let rect = world.rect(thing);
        Placement {
            id: view.id.clone(),
            x: rect.x,
            y: rect.y,
            width: rect.w,
            z: HERE,
            content: PlacementContent::View {
                view: ViewSpec {
                    words: body.words().map(Box::new),
                    ..ViewSpec::clone(&view)
                },
            },
        }
    };
    // What is said about it after it was kept belongs to it as well.
    let whole = now.clone();
    Effect::new(move |was: Option<bool>| {
        let over = body.over.get();
        if was == Some(false) && over && thing.kept.get_untracked() {
            let placement = whole();
            spawn_local(async move {
                if let Err(error) = live::save(&placement).await {
                    world.trouble(error);
                }
            });
        }
        over
    });
    let saving = StoredValue::new(false);
    let turn = move |_| {
        if saving.get_value() {
            return;
        }
        saving.set_value(true);
        let keep = !thing.kept.get_untracked();
        thing.kept.set(keep);
        let (placement, id) = (keep.then(&now), id.clone());
        spawn_local(async move {
            let done = match placement {
                Some(placement) => live::save(&placement).await,
                None => live::forget(&id).await,
            };
            saving.try_set_value(false);
            match done {
                Ok(()) if keep => world.say("Kept. It stands here again next time.", None),
                Ok(()) => world.say("No longer kept. Esc closes it.", None),
                Err(error) => {
                    thing.kept.try_set(!keep);
                    world.trouble(error);
                }
            }
        });
    };
    let pressed = move || thing.kept.get().to_string();
    let word = move || if thing.kept.get() { "Kept" } else { "Keep" };
    view! {
        <button
            type="button"
            class="link w-answer-keep"
            data-testid="pin"
            data-field="keep"
            aria-pressed=pressed
            on:click=turn
        >
            <Sign icon=Icon::Pin />
            {word}
        </button>
    }
}
