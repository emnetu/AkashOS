use akash_proto::{Ask, Notice, NoticeReason};
use leptos::{html, prelude::*};

use super::{Place, Sheet, frame::Frame};
use crate::{
    live,
    motion::{Cue, Rect},
    onboarding::plan,
    shell::Shell,
};

#[component]
pub(super) fn Mounted(sheet: Sheet) -> impl IntoView {
    let canvas = Shell::expect().canvas;
    let root = NodeRef::<html::Div>::new();
    let id = StoredValue::new(sheet.id.clone());
    let place = Memo::new(move |_| {
        id.with_value(|key| {
            canvas
                .sheets
                .with(|sheets| sheets.iter().find(|s| s.id == *key).and_then(|s| s.place))
        })
    });
    let pinned = Signal::derive(move || place.get().is_some());
    let pin = Callback::new(move |()| {
        let (Some(node), Some(wall)) = (root.get_untracked(), canvas.wall.get_untracked()) else {
            return;
        };
        let Some(frame) = node.query_selector(".view").expect("valid frame selector") else {
            return;
        };
        let rect = Rect::of(&frame);
        let next = (!pinned.get_untracked()).then(|| Place {
            x: f64::from(rect.x),
            y: f64::from(rect.y) + f64::from(wall.scroll_top()),
            width: f64::from(rect.w),
            z: canvas.sheets.with_untracked(|all| {
                all.iter()
                    .filter_map(|s| s.place.map(|p| p.z))
                    .max()
                    .unwrap_or(0)
                    .saturating_add(1)
            }),
        });
        canvas.persist(id.get_value(), next, rect);
    });

    if sheet.place.is_none() {
        let view = sheet.view.id.clone();
        Effect::new(move |_| {
            let (Some(node), Some(wall)) = (root.get(), canvas.wall.get()) else {
                return;
            };
            let below = canvas
                .stones()
                .into_iter()
                .map(|r| r.y + r.h + wall.scroll_top() as f32)
                .fold(0.0, f32::max);
            let _ =
                web_sys::HtmlElement::style(&node).set_property("--below", &format!("{below}px"));
            let _ = node.focus();
            wall.set_scroll_top(below.ceil() as i32);
            canvas.motion.gather(&node, &view, sheet.from);
        });
    }
    view! {
        <div class="hanging" node_ref=root data-key=sheet.id tabindex="-1"
            data-kept=move || pinned.get().then_some("")
            inert=move || canvas.notice.with(Option::is_some)
            aria-busy=move || canvas.saving.with(|saving| *saving == Some(id.get_value())).to_string()
            style=move || place.get().map(|p| format!("--x:{}px;--y:{}px;--width:{}px", p.x, p.y, p.width))>
            <Show when=move || !pinned.get() && canvas.history.with(|stack| !stack.is_empty())>
                <button type="button" class="retrace pen-link" on:click=move |e| {
                    canvas.back(Some(Rect::of(&event_target::<web_sys::Element>(&e))));
                }>"Back"</button>
            </Show>
            <Frame spec=(*sheet.view).clone() pinned on_pin=pin
                on_dismiss=Callback::new(move |_| canvas.dismiss()) />
        </div>
    }
}

#[component]
pub(super) fn NoticeSheet(notice: Notice, ask: Option<Ask>) -> impl IntoView {
    let shell = Shell::expect();
    let node = NodeRef::<html::Section>::new();
    let close = move || {
        shell.canvas.notice.set(None);
        shell.motion.home_changed.notify();
    };
    Effect::new(move |_| {
        if let Some(node) = node.get() {
            let _ = node.focus();
            shell.motion.cue(Cue::Scatter {
                at: Rect::of(&node),
            });
        }
    });
    let reason = match notice.reason {
        NoticeReason::InvalidView => "invalid_view",
        NoticeReason::NothingFound => "nothing_found",
        NoticeReason::ProviderUnreachable => "provider_unreachable",
        NoticeReason::ProviderRejected => "provider_rejected",
        NoticeReason::UsageLimit => "usage_limit",
        NoticeReason::Internal => "internal",
    };
    view! {
        <div class="notice-place">
            <section class="canvas-notice" role="alert" tabindex="-1" node_ref=node
                data-testid="notice" data-reason=reason>
                <h2 class="say" data-size="head">{notice.title}</h2>
                <p>{notice.detail}</p>
                {move || (notice.reason == NoticeReason::UsageLimit).then(|| {
                    if plan::using(shell) {
                        view! { <p class="limit">"ChatGPT " <plan::ManageUsage /></p> }.into_any()
                    } else {
                        view! { <p>"Try again later."</p> }.into_any()
                    }
                })}
                <div class="notice-actions">
                    {ask.filter(|_| notice.can_compose_locally).map(|request| view! {
                        <button type="button" class="pen-link" on:click=move |_| {
                            close();
                            live::retry_local(shell, request.clone());
                        }>"Ask without a model"</button>
                    })}
                    <button type="button" class="pen-link" on:click=move |_| close()>"Dismiss"</button>
                </div>
            </section>
        </div>
    }
}
