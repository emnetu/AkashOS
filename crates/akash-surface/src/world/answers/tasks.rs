//! Tasks: one of them whole, and what an answer says after some were ticked off.

use std::collections::HashSet;

use akash_proto::{Item, ItemAction, ItemBody, Provenance, ViewSpec};
use leptos::prelude::*;

use super::{Drill, Here, Way, parts::Tick};
use crate::canvas::cards::format::{Clock, capital, count, typeset};

/// What a sentence can count besides tasks.
const OTHERS: [&str; 7] = [
    "mail", "event", "file", "note", "photo", "picture", "number",
];

fn is_done(item: &Item) -> bool {
    matches!(&item.body, ItemBody::Todo(task) if task.done)
}

/// One whole task. Its name, its project and its date stand above it.
pub fn page(items: Vec<Item>) -> AnyView {
    let here = Here::expect();
    let task = items.into_iter().find_map(|item| match &item.body {
        ItemBody::Todo(task) => Some((task.detail.clone(), item)),
        _ => None,
    });
    let Some((detail, item)) = task else {
        return ().into_any();
    };
    let (id, of) = (item.id.to_string(), typeset(&item.title));
    let related = (!item.links.is_empty()).then(|| Way::related(&item));
    let detail = detail.map(|detail| {
        view! {
            <div class="w-answer-text">
                <p>{typeset(&detail)}</p>
            </div>
        }
    });
    let done = Memo::new({
        let item = item.clone();
        move |_| is_done(&here.now(&item))
    });
    let turn = move |done| here.act(&item, ItemAction::SetDone { done });
    view! {
        <article class="w-answer-letter" data-testid="item" data-item-id=id>
            {detail}
            <p class="line">
                <Tick of done turn word="Done" attr:data-field="done" attr:tabindex="0" />
                {related.map(|way| view! { <Drill way>"See what goes with it"</Drill> })}
            </p>
        </article>
    }
    .into_any()
}

/// The tasks in an answer. What a model said stays as it said it, so it has none.
pub fn of(view: &ViewSpec) -> Vec<Item> {
    let mut seen = HashSet::new();
    let items = view.cards.iter().flat_map(|card| &card.items);
    let tasks = items.filter(|item| matches!(item.body, ItemBody::Todo(_)));
    let tasks = tasks.filter(|item| seen.insert(&item.id));
    let tasks = tasks.filter(|_| matches!(view.provenance, Provenance::Local));
    tasks.cloned().collect()
}

/// A task that was ticked off, or not, since the answer was made.
struct Task {
    title: String,
    was_done: bool,
    is_done: bool,
    due_ms: Option<i64>,
}

/// What a sentence of the answer has to say now that its tasks are like this. There is none
/// while it still holds.
pub fn since(said: &str, tasks: &[Item], here: Here) -> Option<String> {
    let task = |then: &Item| {
        let now = here.now(then);
        Task {
            title: typeset(&then.title),
            was_done: is_done(then),
            is_done: is_done(&now),
            due_ms: match now.body {
                ItemBody::Todo(task) => task.due_ms,
                _ => None,
            },
        }
    };
    let tasks: Vec<Task> = tasks.iter().map(task).collect();
    restated(said, &tasks, here.clock.get())
}

fn restated(said: &str, tasks: &[Task], clock: Clock) -> Option<String> {
    let changed = |task: &&Task| task.was_done != task.is_done;
    let named = |task: &&Task| said.contains(&task.title);
    if !tasks.iter().any(|task| changed(&task)) {
        return None;
    }
    if let Some(task) = tasks.iter().filter(named).find(changed) {
        let now = if task.is_done { "done" } else { "open again" };
        return Some(format!("\u{201c}{}\u{201d} is {now}.", task.title));
    }
    let words = said.to_lowercase();
    if tasks.iter().any(|task| named(&task)) || !words.contains("task") {
        return None;
    }
    if !OTHERS.iter().any(|other| words.contains(other)) {
        return Some(left(tasks, clock));
    }
    // It counts more than tasks, and all of that still holds.
    let done = tasks.iter().filter(|task| task.is_done && !task.was_done);
    let done = match done.count() {
        0 => return None,
        1 => "One task is done now.".to_owned(),
        done => format!("{} tasks are done now.", capital(&count(done as i64))),
    };
    Some(format!("{said} {done}"))
}

/// "12 tasks are left, one overdue and three due today."
fn left(tasks: &[Task], clock: Clock) -> String {
    let words = |number: usize| count(number as i64);
    let all = tasks.len();
    let open = || tasks.iter().filter(|task| !task.is_done);
    let left = open().count();
    // They were asked for because they are done.
    if tasks.iter().all(|task| task.was_done) {
        return match all - left {
            0 => "None of them is done now.".into(),
            1 => format!("One of {} is done.", words(all)),
            done => format!("{} of {} are done.", capital(&words(done)), words(all)),
        };
    }
    let start = match (left, all) {
        (0, 1) => return "Nothing is left to do.".into(),
        (0, 2) => return "Both tasks are done.".into(),
        (0, all) => return format!("All {} tasks are done.", words(all)),
        (1, _) => "One task is left".to_owned(),
        (left, _) => format!("{} tasks are left", capital(&words(left))),
    };
    let late = open().filter(|task| task.due_ms.is_some_and(|due| clock.due(due).1));
    let today = open().filter(|task| {
        let due = task.due_ms.filter(|due| !clock.due(*due).1);
        due.is_some_and(|due| clock.days_away(due) == 0)
    });
    match (late.count(), today.count()) {
        (0, 0) => format!("{start}."),
        (late, 0) => format!("{start}, {} overdue.", words(late)),
        (0, today) => format!("{start}, {} due today.", words(today)),
        (late, today) => format!(
            "{start}, {} overdue and {} due today.",
            words(late),
            words(today)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{Task, restated};
    use crate::canvas::cards::format::Clock;

    const DAY: i64 = 24 * 60 * 60 * 1000;
    const NOON: i64 = 20_000 * DAY + DAY / 2;
    const FIRST: &str = "\u{201c}Pay the invoice\u{201d} is 4 days late.";
    const COUNT: &str = "The most overdue of four open tasks, two overdue and one due today.";

    /// What it says now. Those in `turned` aren't as they were when it was made.
    fn says(said: &str, was_done: bool, turned: &[&str]) -> Option<String> {
        let clock = Clock {
            now_ms: NOON,
            offset_min: 0,
        };
        let tasks = [
            ("Pay the invoice", -4),
            ("Get a photo", -2),
            ("Call Dad", 0),
            ("Pack", 5),
        ];
        let tasks = tasks.map(|(title, days)| Task {
            title: title.into(),
            was_done,
            is_done: was_done != turned.contains(&title),
            due_ms: Some(NOON + days * DAY + DAY / 4),
        });
        restated(said, &tasks, clock)
    }

    #[test]
    fn a_sentence_follows_what_gets_done() {
        let after = |said, turned: &[&str]| says(said, false, turned).unwrap_or_default();
        assert_eq!(after(FIRST, &[]), "");
        assert_eq!(after(COUNT, &[]), "");
        let paid = ["Pay the invoice"];
        assert_eq!(
            after(FIRST, &paid),
            "\u{201c}Pay the invoice\u{201d} is done."
        );
        assert_eq!(
            after(COUNT, &paid),
            "Three tasks are left, one overdue and one due today."
        );
        // The one it names is still late.
        assert_eq!(after(FIRST, &["Call Dad"]), "");
        assert_eq!(
            after(COUNT, &["Call Dad"]),
            "Three tasks are left, two overdue."
        );
        let all = ["Pay the invoice", "Get a photo", "Call Dad", "Pack"];
        assert_eq!(after(COUNT, &all[..3]), "One task is left.");
        assert_eq!(after(COUNT, &all), "All four tasks are done.");
    }

    #[test]
    fn what_it_says_about_other_things_still_holds() {
        let mixed = "Three emails to answer, four tasks and one event.";
        assert_eq!(
            says(mixed, false, &["Call Dad"]),
            Some(format!("{mixed} One task is done now."))
        );
        let other = "Kenji needs the headcount by tomorrow.";
        assert_eq!(says(other, false, &["Call Dad"]), None);
    }

    #[test]
    fn a_finished_task_can_be_open_again() {
        let count = "The last of four finished tasks.";
        assert_eq!(
            says(count, true, &["Pack"]).unwrap(),
            "Three of four are done."
        );
        let last = "\u{201c}Pack\u{201d} was done on 16 December.";
        assert_eq!(
            says(last, true, &["Pack"]).unwrap(),
            "\u{201c}Pack\u{201d} is open again."
        );
    }
}
