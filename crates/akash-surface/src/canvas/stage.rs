use akash_proto::{Notice, NoticeReason};
use leptos::{html, prelude::*};

use super::{Sheet, edge::ReturnPin, frame::Frame, grip::Grip};
use crate::{
    live,
    motion::{Cue, Rect},
    onboarding::plan,
    shell::Shell,
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Lesson {
    Quiet,
    Pin,
    Move,
    Unpin,
    Dismiss,
}

impl Lesson {
    pub(super) fn after(self, was_pinned: bool, pinned: bool) -> Self {
        match (self, was_pinned, pinned) {
            (Self::Pin, false, true) => Self::Move,
            (Self::Move | Self::Unpin, true, true) => Self::Unpin,
            (Self::Move | Self::Unpin, true, false) => Self::Dismiss,
            _ => Self::Quiet,
        }
    }

    fn hint(self) -> Option<&'static str> {
        Some(match self {
            Self::Quiet => return None,
            Self::Pin => "Pin this answer to keep it.",
            Self::Move => "Drag the pin or use the arrow keys.",
            Self::Unpin => "Press the pin again to lift it.",
            Self::Dismiss => "Dismiss or press Esc to let it go.",
        })
    }
}

#[component]
pub(super) fn Mounted(sheet: Sheet) -> impl IntoView {
    let canvas = Shell::expect().canvas;
    let root = NodeRef::<html::Div>::new();
    let id = StoredValue::new(sheet.id.clone());
    let target = StoredValue::new(format!("sheet-{}", sheet.id));
    let name = sheet.view.title.clone();
    let place = Memo::new(move |_| {
        id.with_value(|key| {
            canvas
                .sheets
                .with(|sheets| sheets.iter().find(|s| s.id == *key).and_then(|s| s.place))
        })
    });
    let pinned = Signal::derive(move || place.get().is_some());
    // A return tab must not disappear when it takes focus from the sheet above it.
    let raised = Signal::derive(move || {
        target.with_value(|id| canvas.raised.with(|front| front.as_ref() == Some(id)))
    });
    let grip = Grip::new(canvas, root, id, place);

    let view = sheet.view.id.clone();
    let mut arriving = sheet.place.is_none();
    Effect::new(move |_| {
        let Some(node) = root.get() else { return };
        if pinned.get() {
            return;
        }
        if arriving {
            let _ = node.focus();
        }
        node.scroll_into_view();
        if arriving {
            arriving = false;
            canvas.motion.gather(&node, &view, sheet.from);
        }
    });
    view! {
        <div class="hanging" node_ref=root id=target.get_value() data-key=sheet.id tabindex="-1"
            data-kept=move || pinned.get().then_some("")
            data-raised=move || raised.get().then_some("")
            data-moving=move || grip.moving().then_some("")
            inert=move || canvas.notice.with(Option::is_some)
            aria-busy=move || canvas.saving.with(|saving| *saving == Some(id.get_value())).to_string()
            style=move || grip.style()
            on:pointerdown=move |e| grip.down(e)
            on:pointermove=move |e| grip.drag(e)
            on:pointerup=move |e| grip.up(e, false)
            on:pointercancel=move |e| grip.up(e, true)
            on:lostpointercapture=move |e| grip.up(e, true)
            on:keydown=move |e| grip.key(e)
            on:keyup=move |e| if e.key().starts_with("Arrow") { grip.finish_keys() }
            on:focusin=move |_| if pinned.get_untracked() && !raised.get_untracked() {
                canvas.raised.set(Some(target.get_value()));
            }
            on:focusout=move |_| grip.finish_keys()>
            <Show when=move || !pinned.get() && canvas.history.with(|stack| !stack.is_empty())>
                <button type="button" class="retrace pen-link" on:click=move |e| {
                    canvas.back(Some(Rect::of(&event_target::<web_sys::Element>(&e))));
                }>"Back"</button>
            </Show>
            {move || canvas.lesson.get().hint().map(|text| view! {
                <p class="first-gesture" role="status">{text}</p>
            })}
            <Frame spec=(*sheet.view).clone() pinned on_pin=Callback::new(move |_| grip.toggle())
                on_dismiss=Callback::new(move |_| canvas.dismiss()) />
            <Show when=move || pinned.get() && target.with_value(|key| canvas.edge.with(|edge| edge.strips.contains(key)))>
                <ReturnPin target=target.get_value() title=name.clone() />
            </Show>
        </div>
    }
}

#[component]
pub(super) fn NoticeSheet(notice: Notice, retry: Option<live::Retry>) -> impl IntoView {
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
                    {retry.map(|request| view! {
                        <button type="button" class="pen-link" on:click=move |_| {
                            close();
                            request.locally(shell);
                        }>"Ask without a model"</button>
                    })}
                    <button type="button" class="pen-link" on:click=move |_| close()>"Dismiss"</button>
                </div>
            </section>
        </div>
    }
}
