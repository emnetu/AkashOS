//! One saved file at a time. Only the visible page of paths needs buttons.

use std::sync::Arc;

use akash_proto::ProjectDiff;
use leptos::prelude::*;
use web_sys::KeyboardEvent;

use super::{
    super::{super::focus, Thing, state::Work},
    changes, grouped,
};

const PAGE: usize = 8;
const FIELD: &str = "comparison";

#[derive(Clone, Copy)]
struct Files {
    work: Work,
    thing: Thing,
    project: StoredValue<Arc<ProjectDiff>>,
    at: RwSignal<usize>,
    count: usize,
    list: RwSignal<Option<usize>>,
}

pub(super) fn draw(work: Work, thing: Thing, wanted: RwSignal<Option<String>>) -> AnyView {
    let current = StoredValue::new(None::<Files>);
    let press = move |key: KeyboardEvent| {
        if !key.alt_key() || key.shift_key() || key.meta_key() || key.ctrl_key() {
            return;
        }
        let Some(files) = current.get_value() else {
            return;
        };
        let by = match key.key().as_str() {
            "ArrowDown" => 1,
            "ArrowUp" => -1,
            _ => return,
        };
        key.prevent_default();
        files.turn(by);
    };
    let again = move |_| {
        let path = current
            .get_value()
            .map(|files| files.path(files.at.get_untracked()));
        focus::to_field(work.area.world, thing, FIELD.into());
        wanted.set(path);
    };
    let read = move || {
        current.set_value(None);
        let path = wanted.get();
        changes::load(work, None, move |project| {
            let count = project.files.len();
            let warning = changes::incomplete(&project);
            if count == 0 {
                let why = warning.unwrap_or("Nothing differs from the last commit.");
                return view! { <p role="status">{why}</p> }.into_any();
            }
            let index = path.as_deref().and_then(|path| {
                project
                    .files
                    .iter()
                    .position(|f| f.path == path || f.old_path.as_deref() == Some(path))
            });
            let missing = path
                .as_ref()
                .filter(|_| index.is_none())
                .map(|name| format!("No change is listed for {name}."));
            let files = Files {
                work,
                thing,
                project: StoredValue::new(project),
                at: RwSignal::new(index.unwrap_or(0)),
                count,
                list: RwSignal::new(None),
            };
            current.set_value(Some(files));
            view! {
                {files.nav()}
                {warning.map(|words| view! { <small>{words}</small> })}
                {missing.map(|words| view! { <p class="notice">{words}</p> })}
                <For each=move || [files.at.get()] key=|&index| index
                    children=move |index| files.project.with_value(|p| changes::show(work, &p.files[index])) />
            }.into_any()
        })
    };
    view! {
        <div class="w-work-diff" data-first data-field=FIELD tabindex="0"
            style="display:flex;flex-direction:column;height:100%;contain:inline-size;
                padding:var(--space-3) var(--space-4);gap:var(--space-2)"
            on:keydown=press>
            {read}
            <footer class="change" style="margin-top:auto">
                <button class="link" on:click=again>"Compare again"</button>
            </footer>
        </div>
    }
    .into_any()
}

impl Files {
    fn path(self, index: usize) -> String {
        self.project.with_value(|p| p.files[index].path.clone())
    }

    fn turn(self, by: isize) {
        let at = self.at.get_untracked();
        let next = at.saturating_add_signed(by).min(self.count - 1);
        if at != next {
            self.choose(next);
        }
    }

    fn choose(self, index: usize) {
        // What had the focus may disappear or become disabled at either end.
        focus::to_field(self.work.area.world, self.thing, FIELD.into());
        self.list.set(None);
        if index != self.at.get_untracked() {
            self.at.set(index);
        }
    }

    fn nav(self) -> AnyView {
        let name = move || self.path(self.at.get());
        let many = (self.count > 1).then(|| {
            let label = move || match self.list.get() {
                Some(_) => "Close list".into(),
                None => format!(
                    "File {} of {}",
                    grouped(self.at.get() + 1),
                    grouped(self.count)
                ),
            };
            let toggle = move |_| {
                let start = self.at.get_untracked() / PAGE * PAGE;
                self.list
                    .update(|list| *list = list.is_none().then_some(start));
            };
            view! {
                <button class="link" aria-expanded=move || self.list.get().is_some().to_string()
                    on:click=toggle>{label}</button>
                <button class="link" disabled=move || self.at.get() == 0
                    on:click=move |_| self.turn(-1)>"Previous " <kbd>"Alt Up"</kbd></button>
                <button class="link" disabled=move || self.at.get() + 1 == self.count
                    on:click=move |_| self.turn(1)>"Next " <kbd>"Alt Down"</kbd></button>
            }
        });
        view! {
            <nav class="change" aria-label="Changed files">
                <code style="overflow-wrap:anywhere;margin-right:auto" aria-live="polite">{name}</code>
                {many}
            </nav>
            {move || self.list.get().map(|start| self.page(start))}
        }.into_any()
    }

    fn page(self, start: usize) -> AnyView {
        let end = (start + PAGE).min(self.count);
        let last = (self.count - 1) / PAGE * PAGE;
        let paths = (start..end).map(|at| {
            let label = format!("{}. {}", grouped(at + 1), self.path(at));
            view! {
                <button style="display:block;text-align:left;width:100%;overflow:hidden;text-overflow:ellipsis"
                    on:click=move |_| self.choose(at)><code class="link">{label}</code></button>
            }
        }).collect_view();
        view! {
            <div style="max-height:50%;overflow:auto">
                {paths}
                <div class="change">
                    <button class="link" disabled=start==0 on:click=move |_| self.list.set(Some(0))>"First"</button>
                    <button class="link" disabled=start==0 on:click=move |_| self.list.set(Some(start.saturating_sub(PAGE)))>"Previous 8"</button>
                    <button class="link" disabled=end==self.count on:click=move |_| self.list.set(Some(end))>"Next 8"</button>
                    <button class="link" disabled=end==self.count on:click=move |_| self.list.set(Some(last))>"Last"</button>
                </div>
            </div>
        }.into_any()
    }
}
