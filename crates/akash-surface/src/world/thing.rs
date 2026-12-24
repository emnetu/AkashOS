//! One thing in the world: a frame, its contents, and its short form.
//!
//! The contents are laid out at their own size and drawn at the scale of their slot. The
//! short form covers them while they are too small to read.

use leptos::{either::Either, html, prelude::*};
use wasm_bindgen::JsCast;

use super::{
    keys::Keys,
    measure,
    state::{Thing, World},
};

#[component]
pub fn ThingFrame(thing: Thing) -> impl IntoView {
    let world = World::expect();
    let size = thing.size();
    let measured = size.h == 0.0;
    let aside = measured && thing.is_narrow();
    let full = NodeRef::<html::Div>::new();
    let (body, inside) = (NodeRef::<html::Div>::new(), NodeRef::<html::Div>::new());
    let stand = move |height| {
        if thing.filled.get_untracked() {
            let is_new = !thing.placed.get_untracked();
            world.stand(thing, height);
            if is_new {
                world.asking.answered(thing);
            }
        }
    };
    if aside {
        // Beside the work it may be too low for its contents. They tell their own height.
        measure::size(inside, move |size| {
            let around = full.get_untracked().zip(body.get_untracked());
            let around = around.map(|(full, body)| full.offset_height() - body.offset_height());
            stand(size.h.ceil() + f64::from(around.unwrap_or_default()));
        });
    } else if measured {
        measure::size(full, move |size| stand(size.h));
    } else if thing.loose {
        world.stand(thing, size.h);
    }
    let style = move || {
        let slot = thing.slot.get();
        let height = if measured && !thing.placed.get() {
            "auto".to_owned()
        } else {
            format!("{}px", slot.rect.h)
        };
        format!(
            "left:{}px;top:{}px;width:{}px;height:{height};--w:{}px;--h:{}px;--s:{:.5}",
            slot.rect.x,
            slot.rect.y,
            slot.rect.w,
            slot.rect.w / slot.scale,
            slot.rect.h / slot.scale,
            slot.scale,
        )
    };
    let chosen = move || world.at.get().thing == Some(thing.key);
    let near = move || thing.near.get();
    let contents = move || {
        thing
            .filled
            .get()
            .then(|| thing.body.get_value().draw(world, thing))
    };
    let close = move |event: web_sys::MouseEvent| {
        event.stop_propagation();
        world.close(thing);
    };
    let bar = move || {
        if thing.loose && !thing.kept.get() {
            Either::Left(view! {
                <button
                    class="w-close"
                    data-testid="close"
                    aria-label=move || format!("Close {}", thing.title.get())
                    on:click=close
                >
                    <Keys of="Esc" />
                </button>
            })
        } else {
            // It keeps its room, so what is below it stays as tall as it was.
            Either::Right(view! { <Keys of="Esc" attr:class="w-hint w-out" /> })
        }
    };
    view! {
        <article
            class="w-thing"
            id=format!("thing-{}", thing.key)
            tabindex="-1"
            data-testid="thing"
            data-id=thing.id.get_value()
            data-near=near
            data-loose=thing.loose
            data-measured=measured
            data-aside=aside
            data-placed=move || thing.placed.get()
            data-chosen=chosen
            data-asks=move || world.asking.shows(world, thing)
            aria-label=move || thing.title.get()
            style=style
        >
            <div class="w-full" node_ref=full inert=move || !near()>
                <header class="w-bar" data-drag>
                    <h3 class="w-title">{move || thing.title.get()}</h3>
                    <span class="w-line">{move || thing.line.get()}</span>
                    {bar}
                </header>
                <div class="w-body" node_ref=body>
                    {if aside {
                        Either::Left(view! { <div node_ref=inside>{contents}</div> })
                    } else {
                        Either::Right(contents)
                    }}
                </div>
            </div>
            <button
                class="w-short"
                data-drag
                tabindex=move || if near() { "-1" } else { "0" }
                aria-hidden=move || near().to_string()
                on:click=move |_| world.approach(thing)
            >
                <strong class="w-title">{move || thing.title.get()}</strong>
                <span class="w-line">{move || thing.line.get()}</span>
            </button>
        </article>
    }
}

/// Whether an element belongs to the frame rather than to what is in it, so a hand on it
/// moves the world.
pub fn is_ground(element: &web_sys::Element) -> bool {
    let inside = |selector: &str| element.closest(selector).ok().flatten().is_some();
    if inside(".w-close, .w-need") {
        return false;
    }
    inside("[data-drag]") || !inside(".w-body")
}

/// The nearest thing around an element that can scroll in the direction of a wheel.
pub fn scrolls(element: &web_sys::Element, across: f64, down: f64) -> bool {
    let mut next = Some(element.clone());
    while let Some(at) = next {
        let html = at.unchecked_ref::<web_sys::HtmlElement>();
        let style = window().get_computed_style(html).ok().flatten();
        let allows = |name: &str| {
            style.as_ref().is_some_and(|style| {
                style
                    .get_property_value(name)
                    .is_ok_and(|value| value == "auto" || value == "scroll")
            })
        };
        let tall = at.scroll_height() > at.client_height() + 1;
        let wide = at.scroll_width() > at.client_width() + 1;
        if (down != 0.0 && tall && allows("overflow-y"))
            || (across != 0.0 && wide && allows("overflow-x"))
        {
            return true;
        }
        if at.class_list().contains("w-body") {
            return false;
        }
        next = at.parent_element();
    }
    false
}
