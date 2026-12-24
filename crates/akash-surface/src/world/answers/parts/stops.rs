//! Going through a list with the keys. A list is one stop for `Tab`, and in it the arrows
//! lead from row to row.

use leptos::ev::KeyboardEvent;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement};

/// What the keys stop at: one button in each row, and the one for the rest of them.
const STOPS: &str = "[data-field^='row-'], [data-field='rest']";

/// The name of a row's button. After a list was drawn anew the focus finds it by this.
pub fn name(id: &str) -> String {
    format!("row-{id}")
}

/// Whether a key is meant for something else than what has the focus.
pub fn is_command(event: &KeyboardEvent) -> bool {
    event.ctrl_key() || event.alt_key() || event.meta_key() || event.shift_key()
}

/// Goes on from the row somebody is at. `page` is how many rows are seen at once.
pub fn go(event: &KeyboardEvent, page: usize) {
    let Some(at) = target(event).filter(|_| !is_command(event)) else {
        return;
    };
    let Some(list) = at.closest(".part").ok().flatten() else {
        return;
    };
    let stops = all(&list, STOPS);
    let line = at.closest("tr, li, .rest").ok().flatten();
    let now = line.and_then(|line| stops.iter().position(|stop| line.contains(Some(stop))));
    let key = event.key();
    let to = match next(&key, now, stops.len(), page) {
        Some(to) => stops.get(to).cloned(),
        // Above the first row stands the field that finds some of them.
        None if key == "ArrowUp" && now == Some(0) => first(&list, "[data-field='find']"),
        None => None,
    };
    if let Some(to) = to {
        event.prevent_default();
        let _ = to.focus();
    }
}

/// `↓` on an answer leads into its main part, if keys can do something there.
pub fn enter(event: &KeyboardEvent) {
    if event.key() != "ArrowDown" || is_command(event) {
        return;
    }
    let answer = target(event).filter(|at| at.has_attribute("data-first"));
    let main = answer.and_then(|answer| first(&answer, ".w-answer-piece, .part"));
    if let Some(stop) = main.and_then(|main| first(&main, "[tabindex='0']")) {
        event.prevent_default();
        let _ = stop.focus();
    }
}

/// Goes to a row, or to the whole answer if there is nothing to do in that row.
pub fn go_to(list: &Element, id: &str) {
    let name = name(id);
    let mut stops = all(list, STOPS).into_iter();
    let stop = stops.find(|stop| stop.get_attribute("data-field").as_deref() == Some(&*name));
    let whole = || list.closest("[data-first]").ok().flatten()?.dyn_into().ok();
    if let Some(stop) = stop.or_else(whole) {
        let _ = stop.focus();
    }
}

/// Where a key leads. From above the rows only one key leads in, because the others belong
/// to the field and the headings there.
fn next(key: &str, now: Option<usize>, count: usize, page: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let Some(now) = now else {
        return (key == "ArrowDown").then_some(0);
    };
    let to = match key {
        "ArrowDown" => now + 1,
        "ArrowUp" => now.checked_sub(1)?,
        "PageDown" => now + page,
        "PageUp" => now.saturating_sub(page),
        "Home" => 0,
        "End" => last,
        _ => return None,
    };
    // At its ends the key is left to whoever moves the whole answer.
    Some(to.min(last)).filter(|to| *to != now)
}

fn target(event: &KeyboardEvent) -> Option<Element> {
    event.target()?.dyn_into().ok()
}

fn first(within: &Element, what: &str) -> Option<HtmlElement> {
    within.query_selector(what).ok()??.dyn_into().ok()
}

fn all(within: &Element, what: &str) -> Vec<HtmlElement> {
    let found = within.query_selector_all(what).ok();
    let each = found
        .iter()
        .flat_map(|all| (0..all.length()).map(|at| all.item(at)));
    each.filter_map(|one| one?.dyn_into().ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::next;

    #[test]
    fn keys_go_through_a_list_and_no_further() {
        let from = |now, key| next(key, now, 13, 8);
        assert_eq!(from(Some(3), "ArrowDown"), Some(4));
        assert_eq!(from(Some(3), "ArrowUp"), Some(2));
        assert_eq!(from(Some(3), "PageDown"), Some(11));
        assert_eq!(from(Some(11), "PageDown"), Some(12));
        assert_eq!(from(Some(3), "PageUp"), Some(0));
        assert_eq!(from(Some(3), "End"), Some(12));
        assert_eq!(from(Some(12), "ArrowDown"), None);
        assert_eq!(from(Some(0), "ArrowUp"), None);
        assert_eq!(from(Some(0), "Home"), None);
        assert_eq!(from(Some(3), "x"), None);
    }

    #[test]
    fn only_one_key_leads_in_from_above() {
        assert_eq!(next("ArrowDown", None, 13, 8), Some(0));
        assert_eq!(next("End", None, 13, 8), None);
        assert_eq!(next("ArrowDown", None, 0, 8), None);
    }
}
