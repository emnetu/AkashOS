//! A little of the last sheet stays in sight. Further away, only its pin and name.

use leptos::prelude::*;
use wasm_bindgen::{JsCast, prelude::Closure};
use web_sys::{
    Element, FocusOptions, HtmlElement, ResizeObserver, ScrollBehavior, ScrollIntoViewOptions,
};

use super::Canvas;
use crate::{motion::Rect, shell::Shell};

#[derive(Clone, Default, PartialEq)]
pub(super) struct Edge {
    pub strips: Vec<String>,
    away: Vec<(String, String)>,
}

#[derive(Debug, PartialEq)]
enum Reach {
    Sheet,
    Strip,
    Pin,
}

fn reach(r: Rect, height: f32, above: &[Rect]) -> Reach {
    let bottom = r.y + r.h;
    if r.y >= height || bottom < 44.0 {
        return Reach::Pin;
    }
    // --strip is at most 90px. Allow a pixel for scroll rounding.
    let strip = r.y < 0.0 && bottom <= 91.0;
    let x = r.centre().0;
    let y = if strip { bottom - 22.0 } else { r.y + 20.0 };
    if y >= 0.0
        && above
            .iter()
            .any(|p| x >= p.x && x <= p.x + p.w && y >= p.y && y <= p.y + p.h)
    {
        Reach::Pin
    } else if strip {
        Reach::Strip
    } else {
        Reach::Sheet
    }
}

fn pins(wall: &Element) -> impl Iterator<Item = Element> {
    let pins = wall
        .query_selector_all(".view[data-pinned=true]")
        .expect("valid pin selector");
    (0..pins.length()).filter_map(move |i| pins.item(i)?.dyn_into().ok())
}

impl Canvas {
    /// Only on-screen sheets should displace grain, even on a long wall.
    pub fn stones(self) -> Vec<Rect> {
        let Some(wall) = self.wall.get_untracked() else {
            return Vec::new();
        };
        let height = wall.client_height() as f32;
        pins(&wall)
            .map(|pin| Rect::of(&pin))
            .filter(|r| r.y < height && r.y + r.h > 0.0)
            .collect()
    }

    pub(super) fn measure_edge(self) {
        let Some(wall) = self.wall.get_untracked() else {
            return;
        };
        let height = wall.client_height() as f32;
        let mut edge = Edge::default();
        let raised = self.raised.get_untracked();
        let mut stack: Vec<_> = pins(&wall)
            .map(|pin| {
                let sheet = pin.parent_element().expect("a view hangs on the wall");
                (sheet.id(), pin)
            })
            .collect();
        stack.sort_by_key(|(id, _)| raised.as_ref() == Some(id));
        let mut above = Vec::new();
        for (id, pin) in stack.into_iter().rev() {
            let rect = Rect::of(&pin);
            match reach(rect, height, &above) {
                Reach::Sheet => {}
                Reach::Strip => edge.strips.push(id),
                Reach::Pin => {
                    let title = pin.get_attribute("aria-label").expect("a view has a title");
                    edge.away.push((id, title));
                }
            }
            if rect.y < height && rect.y + rect.h > 0.0 {
                above.push(rect);
            }
        }
        edge.away.reverse();
        if self.edge.with_untracked(|old| *old != edge) {
            self.edge.set(edge);
        }
    }
}

#[component]
pub(super) fn ReturnPin(
    target: String,
    title: String,
    #[prop(optional)] edge: bool,
) -> impl IntoView {
    let calm = Shell::expect().motion.calm;
    let name = format!("Return to {title}");
    let reveal = move |_| {
        let Some(sheet) = document().get_element_by_id(&target) else {
            return;
        };
        let focus = FocusOptions::new();
        focus.set_prevent_scroll(true);
        let _ = sheet
            .unchecked_ref::<HtmlElement>()
            .focus_with_options(&focus);
        let scroll = ScrollIntoViewOptions::new();
        if !calm.get_untracked() {
            scroll.set_behavior(ScrollBehavior::Smooth);
        }
        sheet.scroll_into_view_with_scroll_into_view_options(&scroll);
    };
    view! {
        <button type="button" class="return-pin" aria-label=name on:click=reveal>
            {edge.then(|| view! { <span class="paper" aria-hidden="true"><i></i></span> })}
            <i aria-hidden="true"></i><span>{title}</span>
        </button>
    }
}

#[component]
pub(super) fn EdgePins() -> impl IntoView {
    let canvas = Shell::expect().canvas;
    let resized = Closure::<dyn FnMut()>::new(move || canvas.measure_edge());
    let observer = ResizeObserver::new(resized.as_ref().unchecked_ref())
        .inspect_err(|_| leptos::logging::warn!("The pin markers cannot follow resizing"))
        .ok();
    let watch = StoredValue::new_local((observer, resized));
    Effect::new(move |_| {
        let Some(wall) = canvas.wall.get() else {
            return;
        };
        canvas.raised.track();
        let kept = canvas
            .sheets
            .with(|all| all.iter().any(|s| s.place.is_some()));
        watch.with_value(|(observer, _)| {
            let Some(observer) = observer else {
                canvas.measure_edge();
                return;
            };
            observer.disconnect();
            if kept {
                observer.observe(&wall);
                for pin in pins(&wall) {
                    observer.observe(&pin);
                }
            } else {
                canvas.edge.set(Edge::default());
            }
        });
    });
    on_cleanup(move || {
        watch.try_with_value(|(observer, _)| {
            if let Some(observer) = observer {
                observer.disconnect();
            }
        });
    });
    view! {
        <div class="edge-pins">
            <For each=move || canvas.edge.with(|edge| edge.away.clone()) key=|(id, _)| id.clone()
                children=move |(target, title)| view! { <ReturnPin target title edge=true /> } />
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_covered_pin_gets_its_own_return_even_on_a_visible_sheet() {
        let page = Rect {
            x: 30.0,
            y: 60.0,
            w: 320.0,
            h: 400.0,
        };
        let over_the_writing = Rect { y: 100.0, ..page };
        assert_eq!(reach(page, 600.0, &[over_the_writing]), Reach::Sheet);
        assert_eq!(reach(page, 600.0, &[page]), Reach::Pin);
        let edge = Rect { y: -310.5, ..page };
        assert_eq!(reach(edge, 600.0, &[]), Reach::Strip);
        assert_eq!(reach(edge, 600.0, &[edge]), Reach::Pin);
    }

    #[test]
    fn a_return_stays_available_at_either_end_of_a_long_wall() {
        let page = Rect {
            x: 15.0,
            y: -361.0,
            w: 290.0,
            h: 400.0,
        };
        assert_eq!(reach(page, 568.0, &[]), Reach::Pin);
        assert_eq!(reach(Rect { y: 589.0, ..page }, 568.0, &[]), Reach::Pin);
        assert_eq!(reach(Rect { y: -260.0, ..page }, 568.0, &[]), Reach::Sheet);
    }
}
