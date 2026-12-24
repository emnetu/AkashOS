//! Everything a pull request changes, all files one below the other. The lines of a file are
//! drawn when it comes near, and until then the room they will take is kept for them.

use std::sync::Arc;

use akash_proto::{FileDiff, PullFiles};
use js_sys::Array;
use leptos::prelude::*;
use wasm_bindgen::{JsCast, prelude::Closure};
use web_sys::{
    Element, HtmlElement, IntersectionObserver, IntersectionObserverEntry, IntersectionObserverInit,
};

use super::{Changes, Files, page::View, words};
use crate::world::work::{diff, head::parts, spot::quantity};

/// So many rows fill the tallest window. They are there at once.
const ROWS: usize = 80;
/// A file never shows more of them at first.
const MOST: usize = 100;
/// Someone this near to the beginning of a file is at its beginning.
const SLACK: i32 = 8;

#[component]
pub fn ByFile(view: View) -> impl IntoView {
    let files = move || {
        let changes = view.changes.get()?;
        Some(match changes.files.get() {
            Files::Unasked | Files::Asking => {
                view! { <p class="w-work-late">"Reading what it changes"</p> }.into_any()
            }
            Files::Refused(message) => view! {
                <div class="notice" role="alert">
                    <p>{message}</p>
                    <button
                        class="secondary"
                        on:click=move |_| view.work.try_changes_again(changes)
                    >
                        "Try again"
                    </button>
                </div>
            }
            .into_any(),
            Files::Here(read) => all(view, changes, &read),
        })
    };
    view! { <div class="w-work-all">{files}</div> }
}

fn all(view: View, changes: Changes, read: &Arc<PullFiles>) -> AnyView {
    if read.files.is_empty() {
        return view! { <p class="notice">"It changes no lines."</p> }.into_any();
    }
    let near: Vec<_> = read.files.iter().map(|_| RwSignal::new(false)).collect();
    let mut filled = 0;
    for (near, file) in near
        .iter()
        .zip(&read.files)
        .skip(changes.at.get_untracked())
    {
        near.set(true);
        filled += rows(file);
        if filled > ROWS {
            break;
        }
    }
    view.near.set_value(near.clone());
    watch(view, changes);
    let files = near.into_iter().enumerate();
    let files = files.map(|(at, near)| one(read.clone(), at, near));
    let left_out = (read.left_out > 0).then(|| {
        let more = quantity(read.left_out as usize, "more file");
        view! { <p class="notice">{more} " only on GitHub, because there are so many."</p> }
    });
    view! { {files.collect_view()} {left_out} }.into_any()
}

fn one(read: Arc<PullFiles>, at: usize, near: RwSignal<bool>) -> impl IntoView {
    let file = &read.files[at];
    let path = file.path.clone();
    let name = parts(&path);
    let kind = words::kind(file).map(|kind| view! { <small>{kind}</small> });
    let was = file.old_path.clone().filter(|was| *was != path);
    let was = was.map(|was| view! { <small>"from " <code>{was}</code></small> });
    let signs = words::signs(file);
    let room = format!("--rows:{}", rows(file));
    let lines = move || match near.get() {
        true => diff::file_for(&read.files[at]),
        false => view! { <div class="source w-work-room" style=room.clone()></div> }.into_any(),
    };
    view! {
        <section data-file=at aria-label=path.clone()>
            <header class="line">
                <h4 class="w-work-path">{name}</h4>
                {kind} {was}
                <small class="tail">{signs}</small>
            </header>
            {lines}
        </section>
    }
}

/// About as many rows as a file shows at first.
fn rows(file: &FileDiff) -> usize {
    let rows = file.hunks.iter().map(|hunk| hunk.lines.len() + 1);
    rows.sum::<usize>().clamp(1, MOST)
}

struct Watch {
    observer: IntersectionObserver,
    _notify: Closure<dyn FnMut(Array, IntersectionObserver)>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.observer.disconnect();
    }
}

/// Goes to where someone was, and draws every file that comes nearer than a window.
fn watch(view: View, changes: Changes) {
    let watch = StoredValue::new_local(None::<Watch>);
    Effect::new(move |_| {
        let Some(region) = view.region.get() else {
            return;
        };
        if let Some(depth) = changes.depth.get_value()
            && let Some(file) = view.file(changes.at.get_untracked())
        {
            region.set_scroll_top(file.offset_top() + depth);
        }
        let notify = Closure::new(move |entries: Array, observer: IntersectionObserver| {
            for entry in entries {
                let entry = entry.unchecked_into::<IntersectionObserverEntry>();
                if entry.is_intersecting() {
                    observer.unobserve(&entry.target());
                    view.draw(entry.target());
                }
            }
        });
        let near = IntersectionObserverInit::new();
        near.set_root(Some(&region));
        near.set_root_margin("100% 0px");
        let callback = notify.as_ref().unchecked_ref();
        let Ok(observer) = IntersectionObserver::new_with_options(callback, &near) else {
            // Then all of them are drawn, which takes longer and shows the same.
            return view
                .near
                .with_value(|all| all.iter().for_each(|near| near.set(true)));
        };
        for file in view.files() {
            observer.observe(&file);
        }
        let _notify = notify;
        watch.set_value(Some(Watch { observer, _notify }));
    });
}

impl View {
    fn files(&self) -> Vec<HtmlElement> {
        let Some(region) = self.region.get_untracked() else {
            return Vec::new();
        };
        let Ok(found) = region.query_selector_all("[data-file]") else {
            return Vec::new();
        };
        let files = (0..found.length()).filter_map(|at| found.item(at)?.dyn_into().ok());
        files.collect()
    }

    fn file(&self, at: usize) -> Option<HtmlElement> {
        self.files().into_iter().nth(at)
    }

    fn draw(&self, file: Element) {
        let at = file.get_attribute("data-file");
        let at = at.and_then(|at| at.parse::<usize>().ok());
        self.near.try_with_value(|all| {
            if let Some(near) = at.and_then(|at| all.get(at)) {
                near.set(true);
            }
        });
    }

    /// Goes to the file before or after the one someone reads. Whoever is in the middle of
    /// one comes to its beginning first.
    pub fn turn(&self, by: isize) {
        let Some(changes) = self.changes.get_untracked() else {
            return;
        };
        let count = self.near.with_value(Vec::len);
        let at = changes.at.get_untracked();
        let depth = changes.depth.get_value().unwrap_or_default();
        let stays = match by {
            ..0 => depth > SLACK,
            // What stands above the first file isn't read any more then.
            _ => at == 0 && depth < -SLACK && !self.is_at_end(),
        };
        if count > 0 {
            let next = at.saturating_add_signed(by).min(count - 1);
            self.go(if stays { at } else { next });
        }
    }

    pub fn go(&self, at: usize) {
        let (Some(region), Some(file), Some(changes)) = (
            self.region.get_untracked(),
            self.file(at),
            self.changes.get_untracked(),
        ) else {
            return;
        };
        self.draw(file.clone().into());
        region.set_scroll_top(file.offset_top());
        changes.at.set(at);
        changes
            .depth
            .set_value(Some(region.scroll_top() - file.offset_top()));
    }

    /// Remembers what is read, whenever it has moved.
    pub fn look(&self) {
        let (Some(region), Some(changes)) =
            (self.region.get_untracked(), self.changes.get_untracked())
        else {
            return;
        };
        // Behind a file that was opened from here it has no height.
        let files = self.files();
        if region.client_height() == 0 || files.is_empty() {
            return;
        }
        let top = region.scroll_top();
        let begun = files.iter().take_while(|file| file.offset_top() <= top + 1);
        let at = begun.count().saturating_sub(1);
        let was = changes.at.get_untracked();
        // The last ones can't come to the top. One of them stays the one someone went to.
        let at = if self.is_at_end() { at.max(was) } else { at };
        let Some(file) = files.get(at) else {
            return;
        };
        changes.depth.set_value(Some(top - file.offset_top()));
        if at != was {
            changes.at.set(at);
        }
    }

    fn is_at_end(&self) -> bool {
        self.region.get_untracked().is_some_and(|region| {
            region.scroll_top() + region.client_height() + 1 >= region.scroll_height()
        })
    }
}
