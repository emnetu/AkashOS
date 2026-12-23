//! Permission belongs to one plan, not to the form or to the last reply to arrive.

use std::time::Duration;

use akash_proto::{MayChange, RunGap, RunPlan, RunPreview};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::AbortController;

use crate::live;

enum Check {
    Idle,
    Looking,
    Failed(String),
    Seen(RunPlan, Box<RunPreview>),
}

pub(super) fn check(
    plan: Memo<Option<RunPlan>>,
    sample: bool,
) -> (Memo<bool>, Memo<bool>, impl IntoView) {
    let state = RwSignal::new(Check::Idle);
    let retry = RwSignal::new(());
    Effect::new(move |_| {
        retry.track();
        let Some(plan) = plan.get().filter(|_| !sample) else {
            return state.set(Check::Idle);
        };
        let Ok(stop) = AbortController::new() else {
            return state.set(Check::Failed("The browser couldn’t check access.".into()));
        };
        state.set(Check::Looking);
        let signal = stop.signal();
        let stop = StoredValue::new_local(stop);
        on_cleanup(move || stop.with_value(AbortController::abort));
        let typing = matches!(&plan.may_change, MayChange::Only { paths } if !paths.is_empty());
        let ask = move || {
            spawn_local(async move {
                let reply = live::post("/api/run/preview", &plan, Some(&signal)).await;
                if !signal.aborted() {
                    state.try_set(match reply {
                        Ok(report) => Check::Seen(plan, Box::new(report)),
                        Err(error) => Check::Failed(error.message),
                    });
                }
            });
        };
        if typing {
            match set_timeout_with_handle(ask, Duration::from_millis(200)) {
                Ok(timer) => on_cleanup(move || timer.clear()),
                Err(_) => state.set(Check::Failed("The browser couldn’t check access.".into())),
            }
        } else {
            ask();
        }
    });
    let ready = Memo::new(move |_| {
        plan.with(|now| now.as_ref().is_some_and(|now| {
            sample || state.with(|check| {
                matches!(check, Check::Seen(seen, report) if seen == now && report.hurdles.is_empty())
            })
        }))
    });
    let reconnect = Memo::new(move |_| {
        state.with(|check| {
            matches!(check, Check::Seen(_, report) if report.hurdles.iter().any(|h| h.at == RunGap::With))
        })
    });
    let details = move || {
        state.with(|check| match check {
            Check::Idle => ().into_any(),
            Check::Looking => view! {
                <p role="status" class="w-agents-quiet">"Checking project access…"</p>
            }
            .into_any(),
            Check::Failed(why) => view! {
                <p role="alert">{why.clone()} " "
                    <button class="link word" on:click=move |_| retry.set(())>"Check again"</button>
                </p>
            }
            .into_any(),
            Check::Seen(_, report) => view! {
                {details(report)}
                {(!report.hurdles.is_empty()).then(|| view! {
                    <button class="link" on:click=move |_| retry.set(())>"Check again"</button>
                })}
            }
            .into_any(),
        })
    };
    (ready, reconnect, details)
}

fn details(report: &RunPreview) -> impl IntoView + use<> {
    let rules = (!report.rules.is_empty()).then(|| view! {
        <div>
            <strong>"Project rules"</strong>
            <ul aria-label="Project rules">
                {report.rules.iter().map(|rule| view! { <li><bdi>{rule.clone()}</bdi></li> }).collect_view()}
            </ul>
        </div>
    });
    let ignored = (!report.given_anyway.is_empty()).then(|| {
        view! {
            <p role="status">
                "The copy includes these names even though Git ignores them: "
                <bdi>{report.given_anyway.join(", ")}</bdi>
            </p>
        }
    });
    let excluded = (!report.left_out.is_empty()).then(|| {
        let shown = report.left_out.len();
        let total = report.left_out_count as usize;
        view! {
            <details>
                <summary>"Not in the copy (" {total} ")"</summary>
                {(shown < total).then(|| format!("Showing the first {shown}."))}
                <ul>
                    {report.left_out.iter().map(|file| view! {
                        <li><bdi>{file.path.clone()}</bdi></li>
                    }).collect_view()}
                </ul>
            </details>
        }
    });
    view! {
        {report.hurdles.iter().map(|hurdle| view! { <p role="alert">{hurdle.says.clone()}</p> }).collect_view()}
        {report.unsaved.then_some(view! {
            <p role="status">"The agent gets these lines with your task. Its copy has the last saved version of the file."</p>
        })}
        {ignored}
        {rules}
        {excluded}
        {(!report.whole).then_some(view! { <p>"AkashOS couldn’t check the whole project."</p> })}
        {report.blind_spot.clone().map(|note| view! { <p role="status" class="w-agents-quiet">{note}</p> })}
    }
}
