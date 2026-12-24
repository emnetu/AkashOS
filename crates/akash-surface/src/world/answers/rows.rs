//! Anything as a table: every kind of item with the facts that matter about it. This is
//! what is shown when nothing better is known, so it is never just a list of titles.

use akash_figures::{Now, Reading, Window, Written};
use akash_proto::{Card, Item, ItemAction, ItemBody, ItemId, ItemKind, Metric, Person};
use leptos::prelude::*;

use super::{
    Here, Way,
    parts::{Cell, Column, Head, Row, Table},
    question::act,
};
use crate::canvas::cards::{
    email::is_heard,
    format::{Clock, first, typeset},
    measure::same_days,
};

/// What stands above the rows already, so that no row says it again.
struct Told {
    heard: String,
    /// All of them need a reply.
    waiting: bool,
    /// All of them belong to the same project, or none to any.
    together: bool,
    /// All of them were done when they were asked for.
    done: bool,
}

/// The days a card's numbers cover. The heading of the column and the value both come from
/// here, so that neither can speak of other days than the question did.
#[derive(Debug, Clone, Copy)]
pub struct Days {
    pub count: u16,
    /// 0 when they end today, 1 when they ended yesterday.
    pub ended: u16,
    /// How many days earlier the days are that a change is measured against, for a week or a
    /// month of the calendar.
    pub against: Option<u16>,
}

impl Days {
    pub fn of(card: &Card) -> Self {
        Self {
            count: card.window_days.unwrap_or(30).max(1),
            ended: card.window_ended_days_ago.unwrap_or(0),
            against: card.window_against,
        }
    }

    /// What the value stands under, and what the change stands under.
    fn headings(self, clock: Clock) -> [String; 2] {
        let Self {
            count,
            ended,
            against,
        } = self;
        if let Some(earlier) = against {
            let day = |ago: u16| clock.now_ms - i64::from(ago) * 86_400_000;
            let (first, last) = (day(ended + count - 1), day(ended));
            let days = match count {
                1 => clock.day(last),
                _ => clock.span(first, last),
            };
            return [days, format!("Against {}", same_days(earlier))];
        }
        match (count, ended) {
            (1, 0) => ["Today".into(), "Against yesterday".into()],
            (1, 1) => ["Yesterday".into(), "Against the day before".into()],
            (1, ended) => [format!("{ended} days ago"), "Against the day before".into()],
            (count, 0) => [
                format!("Last {count} days"),
                format!("Against the {count} before"),
            ],
            (count, 1) => [
                format!("{count} days until yesterday"),
                format!("Against the {count} before"),
            ],
            (count, ended) => [
                format!("{count} days until {ended} days ago"),
                format!("Against the {count} before"),
            ],
        }
    }
}

#[component]
pub fn Rows(head: Head, items: Vec<Item>, heard: String, days: Days) -> impl IntoView {
    let here = Here::expect();
    let waits = |item: &Item| matches!(&item.body, ItemBody::Email(mail) if mail.needs_reply);
    let is_done = |item: &Item| matches!(&item.body, ItemBody::Todo(task) if task.done);
    let project = same_project(&items);
    let told = Told {
        heard,
        waiting: items.iter().all(waits),
        together: project.is_some(),
        done: items.iter().all(is_done),
    };
    // What they have in common is said once, above them.
    let mut head = head;
    if let (None, Some(Some(project))) = (&head.about, project) {
        let all = if items.len() == 2 { "Both" } else { "All" };
        head.about = Some(format!("{all} in {}", typeset(&project)));
    }
    let kind = items.first().map(Item::kind);
    let kind = kind.filter(|kind| items.iter().all(|item| item.kind() == *kind));
    let columns = columns(kind, days, &told, here.clock.get_untracked());
    let rows = Signal::derive(move || {
        let clock = here.clock.get();
        let row = |then: &Item| {
            let item = here.now(then);
            Row {
                id: item.id.to_string(),
                way: Some(Way::item(&item)),
                done: match &item.body {
                    ItemBody::Todo(task) if kind.is_some() => Some(task.done),
                    _ => None,
                },
                cells: cells(&item, then, kind.is_some(), clock, &told, days),
            }
        };
        items.iter().map(row).collect::<Vec<_>>()
    });
    let turn = move |(id, done)| act(here.world, ItemId(id), ItemAction::SetDone { done });
    view! { <Table head columns rows noun=noun(kind, 2) turn /> }
}

/// The project all of these tasks belong to, or that none of them has one.
fn same_project(items: &[Item]) -> Option<Option<String>> {
    let project = |item: &Item| match &item.body {
        ItemBody::Todo(task) => Some(task.project.clone()),
        _ => None,
    };
    let (one, others) = items.split_first()?;
    let one = project(one)?;
    let same = |item: &Item| project(item).as_ref() == Some(&one);
    (!others.is_empty() && others.iter().all(same)).then_some(one)
}

/// What such things are called.
pub fn noun(kind: Option<ItemKind>, count: usize) -> &'static str {
    let one = count == 1;
    match kind {
        Some(ItemKind::Email) => ["messages", "message"][usize::from(one)],
        Some(ItemKind::Note) => ["notes", "note"][usize::from(one)],
        Some(ItemKind::Metric) => ["numbers", "number"][usize::from(one)],
        Some(ItemKind::Media) => ["pictures", "picture"][usize::from(one)],
        Some(ItemKind::Todo) => ["tasks", "task"][usize::from(one)],
        Some(ItemKind::File) => ["files", "file"][usize::from(one)],
        Some(ItemKind::Event) => ["events", "event"][usize::from(one)],
        None => ["things", "thing"][usize::from(one)],
    }
}

fn columns(kind: Option<ItemKind>, days: Days, told: &Told, clock: Clock) -> Vec<Column> {
    let words = Column::words;
    match kind {
        Some(ItemKind::Email) => vec![words("From"), words("About"), Column::time("When")],
        Some(ItemKind::Note) => vec![words("Note"), words("Begins"), Column::time("Edited")],
        Some(ItemKind::Metric) => {
            let [value, change] = days.headings(clock);
            vec![
                words("Number"),
                Column::number(value),
                Column::words(change),
                Column::number("Goal"),
            ]
        }
        Some(ItemKind::Media) => vec![
            words("Picture"),
            words("Album"),
            words("Place"),
            Column::time("From"),
        ],
        Some(ItemKind::Todo) => {
            let project = (!told.together).then(|| words("Project"));
            let when = if told.done {
                Column::time("Done")
            } else {
                words("Due")
            };
            let columns = [Some(words("Task")), project, Some(when)];
            columns.into_iter().flatten().collect()
        }
        Some(ItemKind::File) => vec![
            words("File"),
            words("Kind"),
            Column::number("Size"),
            words("By"),
            Column::time("Edited"),
        ],
        Some(ItemKind::Event) => vec![words("What"), words("When"), words("Where"), words("With")],
        None => vec![words("What"), words("Kind"), Column::time("Edited")],
    }
}

/// A row has a cell for every column. What isn't known says so. `then` is the item as it was
/// when it was asked for: a task that gets done stays where it stands.
fn cells(item: &Item, then: &Item, same: bool, clock: Clock, told: &Told, days: Days) -> Vec<Cell> {
    let title = typeset(&item.title);
    let stamp = |ms: i64| Cell::sorted(clock.stamp(ms), ms as f64);
    if !same {
        let kind = noun(Some(item.kind()), 1);
        return vec![Cell::text(title), Cell::text(kind), stamp(item.updated_ms)];
    }
    match &item.body {
        ItemBody::Email(mail) => vec![
            Cell::text(mail.from.name.clone()).small(mail.from.address.clone()),
            Cell::text(if is_heard(&mail.gist, &told.heard) {
                title
            } else {
                typeset(&mail.gist)
            })
            .strong(mail.unread)
            .small((mail.needs_reply && !told.waiting).then(|| "Needs a reply".into())),
            stamp(mail.sent_ms),
        ],
        ItemBody::Note(note) => {
            let begins = note
                .text
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty());
            vec![
                Cell::text(title),
                begins.map_or_else(
                    || Cell::missing("nothing in it"),
                    |begins| Cell::text(typeset(first(begins).0)),
                ),
                stamp(item.updated_ms),
            ]
        }
        ItemBody::Metric(metric) => {
            let mut cells = vec![Cell::text(title)];
            cells.extend(measured(metric, clock, days));
            cells
        }
        ItemBody::Media(media) => vec![
            Cell::text(title).small(Some(typeset(&media.caption))),
            said(media.album.as_deref(), "no album"),
            said(media.place.as_deref(), "not known"),
            stamp(item.created_ms),
        ],
        ItemBody::Todo(todo) => {
            let when = match todo.due_ms {
                _ if told.done && todo.done => {
                    Cell::sorted(clock.stamp(item.updated_ms), then.updated_ms as f64)
                }
                _ if told.done => Cell::sorted("Open again", then.updated_ms as f64),
                due if todo.done => Cell::sorted("Done", due.map_or(f64::MAX, |due| due as f64)),
                Some(due) => {
                    let (words, late) = clock.due(due);
                    Cell::sorted(words, due as f64).strong(late)
                }
                None => Cell::missing("no date"),
            };
            let project = (!told.together).then(|| said(todo.project.as_deref(), "none"));
            let name = Cell::text(title).small(todo.detail.as_deref().map(typeset));
            [Some(name), project, Some(when)]
                .into_iter()
                .flatten()
                .collect()
        }
        ItemBody::File(file) => vec![
            Cell::text(title).small(file.pages.map(pages)),
            Cell::text(file.format.clone()),
            Cell::sorted(size(file.size_bytes), file.size_bytes as f64),
            said(file.author.as_ref().map(|by| by.name.as_str()), "not said"),
            stamp(item.updated_ms),
        ],
        ItemBody::Event(event) => {
            let day = clock.day(event.start_ms);
            vec![
                Cell::text(title),
                Cell::sorted(day, event.start_ms as f64).small(Some(format!(
                    "{} to {}",
                    clock.exact(event.start_ms),
                    clock.exact(event.end_ms)
                ))),
                said(event.place.as_deref(), "no place given"),
                match event.people.as_slice() {
                    [] => Cell::missing("nobody named"),
                    people => Cell::text(together(people)),
                },
            ]
        }
    }
}

fn said(text: Option<&str>, why: &'static str) -> Cell {
    text.map_or_else(|| Cell::missing(why), |text| Cell::text(typeset(text)))
}

/// Those days of a number, what changed, and the goal it has.
fn measured(metric: &Metric, clock: Clock, days: Days) -> [Cell; 3] {
    let window = Window {
        days: days.count,
        ended_days_ago: days.ended,
        against: days.against,
        now: Now {
            ms: clock.now_ms,
            offset_min: clock.offset_min,
        },
    };
    let goal = metric.goal.map_or_else(
        || Cell::missing("none"),
        |goal| Cell::sorted(Written::full(goal, &metric.unit).to_string(), goal),
    );
    let Some(reading) = Reading::of(metric, window) else {
        return [
            Cell::missing("nothing was recorded"),
            Cell::missing("not known"),
            goal,
        ];
    };
    let missing = reading.asked.saturating_sub(reading.recorded);
    let gaps = (missing > 0).then(|| match missing {
        1 => "one day is missing".to_owned(),
        days => format!("{days} days are missing"),
    });
    let change = reading.change.as_ref().map_or_else(
        |_| Cell::missing("too little to compare"),
        |change| Cell::text(change.to_string()),
    );
    [
        Cell::sorted(reading.text.to_string(), reading.value).small(gaps),
        change,
        goal,
    ]
}

pub fn pages(count: u32) -> String {
    match count {
        1 => "One page".into(),
        count => format!("{count} pages"),
    }
}

/// "Priya and Theo", "Priya, Theo and two more".
pub fn together(people: &[Person]) -> String {
    let names: Vec<_> = people.iter().map(|person| person.name.as_str()).collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).into(),
        [one, other] => format!("{one} and {other}"),
        [one, other, last] => format!("{one}, {other} and {last}"),
        [one, other, more @ ..] => format!("{one}, {other} and {} more", more.len()),
    }
}

pub fn size(bytes: u64) -> String {
    let large = |unit: f64, name: &str| {
        let size = bytes as f64 / unit;
        if size < 9.95 {
            format!("{size:.1} {name}")
        } else {
            format!("{size:.0} {name}")
        }
    };
    match bytes {
        1 => "1 byte".into(),
        0..1_000 => format!("{bytes} bytes"),
        1_000..999_500 => large(1e3, "KB"),
        999_500..999_500_000 => large(1e6, "MB"),
        _ => large(1e9, "GB"),
    }
}

#[cfg(test)]
mod tests {
    use super::{Clock, Days, size};

    #[test]
    fn a_number_stands_under_the_days_that_were_asked_for() {
        // Wednesday 23 December 2026, at noon.
        let clock = Clock {
            now_ms: 1_798_027_200_000,
            offset_min: 0,
        };
        let days = |count, ended, against| Days {
            count,
            ended,
            against,
        };
        let value = |count, ended| days(count, ended, None).headings(clock)[0].clone();
        assert_eq!(value(7, 0), "Last 7 days");
        assert_eq!(value(1, 0), "Today");
        assert_eq!(value(1, 1), "Yesterday");
        assert_eq!(value(7, 7), "7 days until 7 days ago");
        // This month, last month, and the first day of a week.
        for (asked, headings) in [
            (
                days(23, 0, Some(30)),
                ["1 to 23 December", "Against the same days the month before"],
            ),
            (
                days(30, 23, Some(31)),
                ["1 to 30 November", "Against the same days the month before"],
            ),
            (
                days(1, 2, Some(7)),
                ["Monday", "Against the same days the week before"],
            ),
        ] {
            assert_eq!(asked.headings(clock), headings);
        }
    }

    #[test]
    fn sizes_keep_two_figures_and_never_reach_a_thousand() {
        let written = [
            1,
            640,
            1_000,
            48_213,
            999_499,
            999_500,
            24_800_000,
            3_100_000_000,
        ];
        assert_eq!(
            written.map(size),
            [
                "1 byte",
                "640 bytes",
                "1.0 KB",
                "48 KB",
                "999 KB",
                "1.0 MB",
                "25 MB",
                "3.1 GB"
            ]
        );
    }
}
