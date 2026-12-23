//! What going back to the version someone is at would change, below its line.
//!
//! It's there to read before anyone can go back. The service needs a while for that in a
//! large project, and says how far it is.

use std::time::Duration;

use akash_proto::{
    Checkpoint, CheckpointDoing, CheckpointWork, Deed, RestorePreview, RestoreScope,
};
use leptos::{leptos_dom::helpers::TimeoutHandle, prelude::*};

use super::{
    changes::Page,
    effect::{self, Effect as Outcome, Part, Way, counted},
    versions::Compared,
};
use crate::{canvas::cards::format::Clock, world::keys::Keys};

/// What takes longer than this says so.
const LATE: Duration = Duration::from_millis(400);

/// Goes back to the version someone is at, if they can see what that changes.
pub fn go(page: Page, scope: RestoreScope) {
    let Some(to) = page.versions.at.get_untracked() else {
        return;
    };
    let seen = page.versions.compared.with_untracked(|compared| {
        let preview = compared.get(&to)?.as_ref().ok()?;
        Some(preview.seen.clone())
    });
    let project = untrack(|| page.versions.project());
    if let (Some(seen), Some(project)) = (seen, project) {
        page.typed.set_value(false);
        page.world.run(Deed::GoBack {
            project,
            to,
            scope,
            seen,
        });
    }
}

/// What Enter does: only what the button says that is there.
pub fn enter(page: Page) {
    let Some(at) = page.versions.at.get_untracked() else {
        return;
    };
    let way = page.versions.compared.with_untracked(|compared| {
        let preview = compared.get(&at)?.as_ref().ok()?;
        Some(effect::of(preview, &[]).way)
    });
    if matches!(way, Some(Way::Whole | Way::Others)) {
        go(page, RestoreScope::Files);
    }
}

pub fn draw(page: Page, version: &Checkpoint, name: String, clock: Clock) -> impl IntoView + use<> {
    let (versions, back) = (page.versions, page.back);
    let id = version.id.clone();
    let compared = Memo::new(move |_| versions.compared.with(|all| all.get(&id).cloned()));
    let id = version.id.clone();
    let is_going = Memo::new(move |_| back.to.with(|to| to.as_ref() == Some(&id)));
    let is_late =
        late(move || is_going.get() || versions.is_old.get() || compared.with(Option::is_none));
    let at_ms = version.at_ms;
    let going = format!("Putting {name} back…");
    let progress = move || {
        let what = match is_going.get() {
            true => &going,
            false => "Looking at what would change…",
        };
        let said = progress(what, versions.work().as_ref());
        is_late
            .get()
            .then(|| view! { <p class="w-system-quiet">{said}</p> })
    };
    view! {
        <div class="w-system-ahead">
            {move || {
                let compared = compared.get()?;
                Some(outcome(page, compared, &name, at_ms, &clock, is_going))
            }}
            {progress}
        </div>
    }
}

fn outcome(
    page: Page,
    compared: Compared,
    name: &str,
    at_ms: i64,
    clock: &Clock,
    is_going: Memo<bool>,
) -> AnyView {
    let preview = match compared {
        Ok(preview) => preview,
        Err(message) => {
            let again = move |_| {
                page.versions.forget();
                page.versions.compare();
            };
            return view! {
                <p role="alert">{message}</p>
                <button class="secondary" on:mousedown=move |event| page.hold(&event) on:click=again>
                    "Try again"
                </button>
            }
            .into_any();
        }
    };
    let known = page.versions.never_kept();
    let Outcome {
        way,
        parts,
        stays,
        commits,
    } = effect::of(&preview, &known);
    let moment = effect::moment(clock, at_ms);
    let enter = |label: String| {
        view! {
            <button
                class="primary"
                tabindex="-1"
                disabled=move || is_going.get()
                on:click=move |_| go(page, RestoreScope::Files)
            >
                {label}
                " "
                <Keys of="Enter" />
            </button>
        }
        .into_any()
    };
    let other = |label: &'static str, scope: RestoreScope| {
        view! {
            <button
                class="secondary"
                disabled=move || is_going.get()
                on:mousedown=move |event| page.hold(&event)
                on:click=move |_| go(page, scope.clone())
            >
                {label}
            </button>
        }
        .into_any()
    };
    let is_same = is_same(&preview);
    let head = match way {
        Way::Whole => enter(format!("Put {name} back to {}", effect::time(clock, at_ms))),
        Way::Others => enter("Put the others back".into()),
        Way::Doubtful => {
            let doubt = "This folder may hold another project by now.";
            view! {
                <p>{format!("Hardly a file here was there {moment}. {doubt}")}</p>
                {other("Put it back anyway", RestoreScope::Files)}
            }
            .into_any()
        }
        Way::Closed if is_same && commits => view! {
            <p>{format!("The files of {name} are exactly as they were {moment}.")}</p>
            {other("Take the commits back too", RestoreScope::FilesAndHistory)}
        }
        .into_any(),
        Way::Closed if is_same => {
            view! { <p>{format!("{name} is exactly as it was {moment}.")}</p> }.into_any()
        }
        Way::Closed => ().into_any(),
    };
    let commits = (commits && way != Way::Closed)
        .then(|| view! { <p class="w-system-quiet">"Commits since then stay."</p> });
    let quiet = |text: String| view! { <p class="w-system-quiet">{text}</p> };
    view! {
        <div role="status">
            {head}
            {parts.into_iter().map(|part| changed(page, part)).collect_view()}
            {commits}
            {stays.into_iter().map(quiet).collect_view()}
        </div>
    }
    .into_any()
}

fn is_same(preview: &RestorePreview) -> bool {
    let lists = [
        &preview.comes_back,
        &preview.changes_back,
        &preview.goes_away,
    ];
    preview.blocked_count == 0 && lists.iter().all(|list| list.entries_count == 0)
}

/// "Deletes a.rs, b.rs and 12 more.", where "12 more" shows all of them.
fn changed(page: Page, part: Part) -> impl IntoView {
    let is_open = RwSignal::new(false);
    let (first, more) = part.short();
    let rest = (more > 0).then(|| {
        view! {
            " and "
            <button
                class="word"
                aria-expanded=move || is_open.get().to_string()
                on:mousedown=move |event| page.hold(&event)
                on:click=move |event| {
                    event.stop_propagation();
                    is_open.update(|is_open| *is_open = !*is_open);
                }
            >
                {format!("{} more", counted(more))}
            </button>
        }
    });
    let Part { does, names, count } = part;
    let all = move || {
        is_open.get().then(|| {
            let unnamed = count.saturating_sub(names.len() as u64);
            let unnamed = (unnamed > 0).then(|| format!("and {} more", counted(unnamed)));
            let names = names.iter().cloned().chain(unnamed);
            let names = names.map(|name| view! { <li>{name}</li> });
            view! { <ul class="w-system-names">{names.collect_view()}</ul> }
        })
    };
    view! {
        <p class="w-system-quiet">{does} " " {first} {rest} "."</p>
        {all}
    }
}

fn progress(what: &str, work: Option<&CheckpointWork>) -> String {
    match work {
        Some(work) if work.doing == CheckpointDoing::Waiting => {
            "Another project has its turn first.".into()
        }
        Some(CheckpointWork {
            files,
            of: Some(of),
            ..
        }) if *of > 0 => format!("{what} {} of {} files", counted(*files), counted(*of)),
        _ => what.into(),
    }
}

/// Whether this has been going on for so long that someone wonders about it.
pub fn late(is_on: impl Fn() -> bool + Send + Sync + 'static) -> ReadSignal<bool> {
    let is_late = RwSignal::new(false);
    let is_on = Memo::new(move |_| is_on());
    let timer: StoredValue<Option<TimeoutHandle>> = StoredValue::new(None);
    let stop = move || {
        if let Some(timer) = timer.try_update_value(Option::take).flatten() {
            timer.clear();
        }
    };
    Effect::new(move |_| {
        stop();
        if is_on.get() {
            let ring = set_timeout_with_handle(move || is_late.set(true), LATE);
            timer.set_value(ring.ok());
        } else {
            is_late.set(false);
        }
    });
    on_cleanup(stop);
    is_late.read_only()
}
