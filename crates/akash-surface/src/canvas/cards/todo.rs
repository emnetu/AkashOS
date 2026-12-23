//! Tasks, on your own paper. A box is drawn by hand, and ticking it is one stroke of the
//! pen. What is important gets a box that was gone over twice.

use akash_proto::{Card, DrillTarget, Importance, Item, ItemAction, ItemBody, Todo};
use leptos::prelude::*;

use super::{Desk, Drill, Ground, Turned, beside, format::typeset};

/// Three boxes by the same hand. The pen starts and ends a little past the corner.
const BOXES: [&str; 3] = [
    "M6.4 6.9C11 6.1 17 6 22.1 6.5C22.6 11 22.7 17 22 22.2C17 22.7 11 22.8 6.1 22.1C5.6 17 5.5 11.5 6.5 5.2",
    "M5.3 6.5C12 6.9 17 5.8 22.4 6.2C22 12 22.9 16 22.3 21.7C16 22.1 12 22.9 5.9 22.3C6.4 16.5 5.4 12 6 5.7",
    "M6.8 5.8C11.5 6.6 16.5 6.2 21.7 6.7C22.5 11.5 21.9 17.5 22.4 22.4C17 21.9 11.5 22.5 5.8 21.9C6.1 17 5.9 10.5 5.6 6.4",
];
const TICKS: [&str; 3] = [
    "M8.6 14.2C10.2 15.8 11.7 17.9 12.8 20.4C15.5 13.8 19.7 7.4 25.9 2.4",
    "M9 13.4C10.4 15.4 11.5 17.4 12.5 19.8C15.2 13 20.2 6.6 26.4 3.2",
    "M8.2 13.8C10 15.2 11.8 17.4 13.2 20.2C15.4 14.4 19 8.2 25 1.8",
];

pub fn draw(card: Card) -> impl IntoView {
    let tasks: Vec<_> = card
        .items
        .into_iter()
        .filter_map(|item| match &item.body {
            ItemBody::Todo(todo) => Some((todo.clone(), item)),
            _ => None,
        })
        .collect();
    match card.variant.as_str() {
        "task" => tasks.into_iter().next().map(task).into_any(),
        "grouped" => grouped(tasks).into_any(),
        _ => checklist(tasks).into_any(),
    }
}

/// Whether a task is done now, which may not be what it was when its view was made.
fn done(item: &Item) -> Memo<bool> {
    let (desk, item) = (Desk::expect(), item.clone());
    Memo::new(move |_| matches!(desk.now(&item).body, ItemBody::Todo(todo) if todo.done))
}

/// When it is due, with a turned corner once that is over. Its group may have said it.
fn due(todo: &Todo, done: Memo<bool>, group: &str) -> Option<impl IntoView + use<>> {
    let clock = Desk::expect().clock;
    let group = group.to_owned();
    todo.due_ms.map(|due_ms| {
        move || {
            let (words, late) = clock.get().due(due_ms);
            let late = late && !done.get();
            view! {
                <span class="due small" data-late=late.to_string()>
                    {late.then(|| view! { <Turned why="Late: " /> })}
                    {(!done.get() && words != group).then_some(words)}
                </span>
            }
        }
    })
}

#[component]
fn Tick(item: Item, important: Importance, done: Memo<bool>) -> impl IntoView {
    let desk = Desk::expect();
    let hand = item.id.0.bytes().map(usize::from).sum::<usize>();
    let again = (important == Importance::High).then(|| {
        view! { <path class="box again" d=BOXES[(hand + 1) % 3]></path> }
    });
    let label = typeset(&item.title);
    let id = item.id;
    let act = move |_| {
        let done = !done.get_untracked();
        desk.act.run((id.clone(), ItemAction::SetDone { done }));
    };
    view! {
        <button
            type="button"
            role="checkbox"
            class="tick"
            aria-checked=move || done.get().to_string()
            aria-label=label
            data-important=format!("{important:?}").to_lowercase()
            on:click=act
        >
            <svg viewBox="0 0 28 28" aria-hidden="true">
                <path class="box" d=BOXES[hand % 3]></path>
                {again}
                <path class="stroke" d=TICKS[hand % 3] pathLength="1"></path>
            </svg>
        </button>
    }
}

fn row((todo, item): (Todo, Item), words: bool, group: &str) -> impl IntoView + use<> {
    let done = done(&item);
    let id = item.id.clone();
    let detail = todo.detail.as_deref().filter(|_| words).map(typeset);
    view! {
        <li
            class="todo"
            data-testid="item"
            data-item-id=item.id.0.clone()
            data-done=move || done.get().to_string()
        >
            <Tick item=item.clone() important=todo.priority done />
            <Drill class="todo-open written" to=DrillTarget::Item { id }>
                <span class="todo-title">
                    <span>{typeset(&item.title)}</span>
                </span>
                {detail.map(|detail| view! { <span class="todo-detail">{detail}</span> })}
            </Drill>
            {due(&todo, done, group)}
        </li>
    }
}

fn checklist(tasks: Vec<(Todo, Item)>) -> impl IntoView {
    let words = tasks.len() <= 5;
    view! {
        <div class="sheet todos">
            <Ground />
            <ul>{tasks.into_iter().map(|task| row(task, words, "")).collect_view()}</ul>
        </div>
    }
}

/// By project. When there is only one of those, by when it has to be done.
pub(crate) fn groups(
    tasks: Vec<(Todo, Item)>,
    days: impl Fn(i64) -> i64,
) -> Vec<(String, Vec<(Todo, Item)>)> {
    let project = |todo: &Todo| todo.project.clone().unwrap_or_else(|| "Other".into());
    let first = tasks.first().map(|(todo, _)| project(todo));
    let several = tasks.iter().any(|(todo, _)| Some(project(todo)) != first);
    let period = |todo: &Todo| match todo.due_ms.map(&days) {
        _ if todo.done => "Done",
        None => "Some day",
        Some(..0) => "Late",
        Some(0) => "Today",
        Some(1..=6) => "This week",
        Some(_) => "Later",
    };
    let mut found: Vec<(String, Vec<_>)> = Vec::new();
    for task in tasks {
        let name = if several {
            project(&task.0)
        } else {
            period(&task.0).into()
        };
        match found.iter_mut().find(|group| group.0 == name) {
            Some((_, group)) => group.push(task),
            None => found.push((name, vec![task])),
        }
    }
    found
}

fn grouped(tasks: Vec<(Todo, Item)>) -> impl IntoView {
    let clock = Desk::expect().clock.get_untracked();
    view! {
        <div class="sheet todos grouped">
            <Ground />
            {groups(tasks, |due| clock.days_away(due))
                .into_iter()
                .map(|(name, tasks)| {
                    let rows = tasks.into_iter().map(|task| row(task, false, &name));
                    let rows = rows.collect_view();
                    view! {
                        <section>
                            <h3 class="credit-name">{typeset(&name)}</h3>
                            <ul>{rows}</ul>
                        </section>
                    }
                })
                .collect_view()}
        </div>
    }
}

fn task((todo, item): (Todo, Item)) -> impl IntoView {
    let done = done(&item);
    view! {
        <div
            class="sheet page task"
            data-testid="item"
            data-item-id=item.id.0.clone()
            data-done=move || done.get().to_string()
        >
            <Ground />
            <div class="margin small quiet">
                {due(&todo, done, "")}
                {todo.project.as_deref().map(|project| view! { <p>{typeset(project)}</p> })}
                {beside(&item)}
            </div>
            <div class="written ruled">
                <Tick item=item.clone() important=todo.priority done />
                <h3 class="todo-title">
                    <span>{typeset(&item.title)}</span>
                </h3>
                {todo.detail.as_deref().map(|detail| view! { <p>{typeset(detail)}</p> })}
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(project: Option<&str>, due_ms: Option<i64>, done: bool) -> (Todo, Item) {
        let todo = Todo {
            done,
            due_ms,
            priority: Importance::Normal,
            project: project.map(Into::into),
            detail: None,
        };
        let item = Item {
            id: "todo".into(),
            title: String::new(),
            created_ms: 0,
            updated_ms: 0,
            tags: Vec::new(),
            links: Vec::new(),
            sample: true,
            body: ItemBody::Todo(todo.clone()),
        };
        (todo, item)
    }

    #[test]
    fn one_project_is_shared_out_by_when() {
        let names = |tasks: Vec<_>| -> Vec<(String, usize)> {
            let groups = groups(tasks, |due| due);
            groups.into_iter().map(|g| (g.0, g.1.len())).collect()
        };
        let (home, work) = (Some("Home"), Some("Work"));
        assert_eq!(
            names(vec![
                task(home, Some(0), false),
                task(work, None, false),
                task(home, None, true),
                task(None, None, false)
            ]),
            [("Home".into(), 2), ("Work".into(), 1), ("Other".into(), 1)]
        );
        assert_eq!(
            names(vec![
                task(home, Some(-2), false),
                task(home, Some(0), false),
                task(home, Some(3), false),
                task(home, Some(5), false),
                task(home, Some(-9), true)
            ]),
            [
                ("Late".into(), 1),
                ("Today".into(), 1),
                ("This week".into(), 2),
                ("Done".into(), 1)
            ]
        );
    }
}
