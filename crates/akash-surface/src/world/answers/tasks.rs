//! Tasks: one of them whole, and what an answer says after some were ticked off.

use std::collections::HashSet;

use akash_proto::{Item, ItemAction, ItemBody, ItemKind, Provenance, ViewSpec};
use leptos::prelude::*;

use super::{Drill, Here, Way, parts::Tick, rows::noun};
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
    let left = tasks.iter().filter(|task| task.was_done || !task.is_done);
    let was = Count::of(tasks, clock).among_others();
    recounted(said, &was, &Count::of(left, clock).among_others())
}

/// How many tasks there are, and how many of them are late or due today.
#[derive(Default)]
struct Count {
    all: usize,
    late: usize,
    today: usize,
}

impl Count {
    fn of<'a>(tasks: impl IntoIterator<Item = &'a Task>, clock: Clock) -> Self {
        let mut count = Self::default();
        for task in tasks {
            count.all += 1;
            match task.due_ms {
                Some(due) if clock.due(due).1 => count.late += 1,
                Some(due) if clock.days_away(due) == 0 => count.today += 1,
                _ => {}
            }
        }
        count
    }

    /// The words an answer has for them in a list with other things, where they can take up
    /// two places: "three tasks due today, two overdue and one event".
    fn among_others(&self) -> Vec<String> {
        let Self { all, late, today } = *self;
        let tasks = |number: usize| {
            let noun = noun(Some(ItemKind::Todo), number);
            format!("{} {noun}", words(number))
        };
        if all == 0 {
            vec![tasks(0)]
        } else if late == all {
            let noun = noun(Some(ItemKind::Todo), all);
            vec![format!("{} overdue {noun}", words(all))]
        } else if today == all {
            vec![format!("{} due today", tasks(all))]
        } else if today + late == all {
            let today = format!("{} due today", tasks(today));
            vec![today, format!("{} overdue", words(late))]
        } else if late > 0 {
            vec![format!("{} with {} overdue", tasks(all), words(late))]
        } else {
            vec![tasks(all)]
        }
    }
}

/// As an answer writes a number: "ten", but "11".
fn words(number: usize) -> String {
    if number > 10 {
        number.to_string()
    } else {
        count(number as i64)
    }
}

/// The same list with other words in the place of `was`. There is none if it doesn't have
/// those, because then it counted something else.
fn recounted(said: &str, was: &[String], now: &[String]) -> Option<String> {
    let list = said.strip_suffix('.')?;
    let parts: Vec<&str> = match list.rsplit_once(" and ") {
        Some((start, last)) => start.split(", ").chain([last]).collect(),
        None => list.split(", ").collect(),
    };
    // "Yes: six tasks", "one task tomorrow"
    let around = |part: &str, was: &str| {
        let at = part.to_lowercase().find(was)?;
        let (before, after) = (&part[..at], part.get(at + was.len()..)?);
        let clear =
            !before.ends_with(char::is_alphanumeric) && !after.starts_with(char::is_alphanumeric);
        clear.then(|| (before.to_owned(), after.to_owned()))
    };
    let (at, found) = parts
        .windows(was.len())
        .enumerate()
        .find_map(|(at, here)| {
            let pairs = here.iter().zip(was);
            let found: Option<Vec<_>> = pairs.map(|(part, was)| around(part, was)).collect();
            Some((at, found?))
        })?;
    let mut now = now.to_vec();
    now.first_mut()?.insert_str(0, &found.first()?.0);
    now.last_mut()?.push_str(&found.last()?.1);
    let mut parts: Vec<String> = parts.into_iter().map(str::to_owned).collect();
    parts.splice(at..at + was.len(), now);
    let last = parts.pop()?;
    let list = match parts.is_empty() {
        true => last,
        false => format!("{} and {last}", parts.join(", ")),
    };
    Some(format!("{}.", capital(&list)))
}

/// "12 tasks are left, one overdue and three due today."
fn left(tasks: &[Task], clock: Clock) -> String {
    let all = tasks.len();
    let open = Count::of(tasks.iter().filter(|task| !task.is_done), clock);
    // They were asked for because they are done.
    if tasks.iter().all(|task| task.was_done) {
        return match all - open.all {
            0 => "None of them is done now.".into(),
            1 => format!("One of {} is done.", words(all)),
            done => format!("{} of {} are done.", capital(&words(done)), words(all)),
        };
    }
    let start = match (open.all, all) {
        (0, 1) => return "Nothing is left to do.".into(),
        (0, 2) => return "Both tasks are done.".into(),
        (0, all) => return format!("All {} tasks are done.", words(all)),
        (1, _) => "One task is left".to_owned(),
        (left, _) => format!("{} tasks are left", capital(&words(left))),
    };
    match (open.late, open.today) {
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
        let after = |said, turned: &[&str]| says(said, false, turned).unwrap_or_default();
        let first = "Four tasks with two overdue, four events and one note.";
        assert_eq!(
            after(first, &["Pay the invoice"]),
            "Three tasks with one overdue, four events and one note."
        );
        assert_eq!(
            after(first, &["Pay the invoice", "Get a photo"]),
            "Two tasks, four events and one note."
        );
        let last = "Yes: one event and four tasks with two overdue tomorrow.";
        assert_eq!(
            after(last, &["Call Dad", "Pack"]),
            "Yes: one event and two overdue tasks tomorrow."
        );
        // One part becomes two, and "and" goes to the last of them.
        assert_eq!(
            after("One event and four tasks with two overdue.", &["Pack"]),
            "One event, one task due today and two overdue."
        );
        let all = ["Pay the invoice", "Get a photo", "Call Dad", "Pack"];
        assert_eq!(after(first, &all), "No tasks, four events and one note.");
        // Other tasks than those in the answer.
        assert_eq!(after("Nine tasks and one event.", &["Pack"]), "");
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
