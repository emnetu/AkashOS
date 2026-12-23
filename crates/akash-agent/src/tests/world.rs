//! An in-memory stand-in for the sample world, read from `world.txt`.

use std::collections::HashMap;

use akash_proto::*;

use crate::intent::Day;

const DAY: i64 = 86_400_000;

/// Tuesday 22 December 2026, 09:20 where the person is, eight hours behind UTC.
pub(crate) const TODAY: Day = Day {
    now: (1_797_897_600 + 9 * 3600 + 20 * 60 + 8 * 3600) * 1000,
    offset: -480,
};

/// "-3 12:00" as a time around the person's local day.
fn moment(day: Day, text: &str) -> i64 {
    let (days, time) = text.trim().split_once(' ').unwrap();
    let (hours, minutes) = time.split_once(':').unwrap();
    let offset = i64::from(day.offset) * 60_000;
    let midnight = (day.now + offset).div_euclid(DAY) * DAY - offset;
    midnight
        + days.parse::<i64>().unwrap() * DAY
        + hours.parse::<i64>().unwrap() * 3_600_000
        + minutes.parse::<i64>().unwrap() * 60_000
}

fn some(text: &str) -> Option<String> {
    (!text.is_empty() && text != "-").then(|| text.to_owned())
}

pub(crate) fn world(day: Day) -> Vec<Item> {
    let mut people = HashMap::new();
    let mut items = vec![];
    for line in include_str!("world.txt").lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cells: Vec<_> = line.split('|').map(str::trim).collect();
        let cell = |i: usize| cells.get(i).copied().unwrap_or_default();
        if let Some(key) = cell(0).strip_prefix('@') {
            people.insert(
                key.to_owned(),
                Person {
                    name: cell(1).into(),
                    address: some(cell(2)),
                    role: some(cell(3)),
                },
            );
            continue;
        }
        let who = |text: &str| -> Vec<Person> {
            text.split_whitespace()
                .filter_map(|key| people.get(key.strip_prefix('@')?).cloned())
                .collect()
        };
        let links = |text: &str| -> Vec<Link> {
            text.split_whitespace()
                .map(|link| {
                    let (relation, to) = link.split_once(':').unwrap();
                    Link {
                        to: to.into(),
                        relation: match relation {
                            "attachment" => Relation::Attachment,
                            "mentions" => Relation::Mentions,
                            "about" => Relation::About,
                            "part_of" => Relation::PartOf,
                            "follows_up" => Relation::FollowsUp,
                            other => panic!("{other}"),
                        },
                    }
                })
                .collect()
        };
        let tags = |text: &str| -> Vec<String> {
            text.split(',')
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
                .collect()
        };
        let words = |text: &str| text.replace("\\n", "\n");
        let importance = |flags: &str| match flags.split_whitespace().next() {
            Some("high") => Importance::High,
            Some("low") => Importance::Low,
            _ => Importance::Normal,
        };
        let (title, at, tag, link, body) = match cell(0) {
            "email" => {
                let sent_ms = moment(day, cell(3));
                let flags = cell(4);
                let body = ItemBody::Email(Email {
                    from: who(cell(2)).remove(0),
                    to: vec![],
                    gist: cell(6).into(),
                    text: words(cell(7)),
                    sent_ms,
                    unread: flags.contains("unread"),
                    needs_reply: flags.contains("reply"),
                    importance: importance(flags),
                    thread: flags
                        .split_whitespace()
                        .find_map(|f| f.strip_prefix("thread="))
                        .map(Into::into),
                });
                (cell(5), sent_ms, vec![], links(cell(8)), body)
            }
            "todo" => {
                let flags = cell(4);
                let done = flags.split("done=").nth(1);
                let at = done.map_or(day.now - 20 * DAY, |d| moment(day, &format!("{d} 18:00")));
                let body = ItemBody::Todo(Todo {
                    done: done.is_some(),
                    due_ms: Some(moment(day, cell(3))),
                    priority: importance(flags),
                    project: some(cell(5)),
                    detail: some(cell(6)),
                });
                (cell(2), at, vec![], links(cell(7)), body)
            }
            "file" => {
                let body = ItemBody::File(FileRef {
                    format: cell(4).into(),
                    extension: cell(5).into(),
                    size_bytes: cell(6).parse().unwrap(),
                    pages: cell(7).parse().ok(),
                    author: who(cell(8)).pop(),
                    summary: cell(9).into(),
                    cover: None,
                });
                (
                    cell(2),
                    moment(day, cell(3)),
                    tags(cell(10)),
                    links(cell(11)),
                    body,
                )
            }
            "note" => {
                let body = ItemBody::Note(Note {
                    text: words(cell(5)),
                });
                (
                    cell(2),
                    moment(day, cell(3)),
                    tags(cell(4)),
                    links(cell(6)),
                    body,
                )
            }
            "event" => {
                let (start, end) = cell(3).split_once('-').map_or_else(
                    || panic!("{line}"),
                    |(a, b)| {
                        // A leading minus belongs to the day, not to the range.
                        if a.is_empty() {
                            let (a, end) = b.split_once('-').unwrap();
                            (format!("-{a}"), end)
                        } else {
                            (a.to_owned(), b)
                        }
                    },
                );
                let start_ms = moment(day, &start);
                let on = start.split_once(' ').unwrap().0;
                let body = ItemBody::Event(Event {
                    start_ms,
                    end_ms: moment(day, &format!("{on} {end}")),
                    place: some(cell(4)),
                    people: who(cell(5)),
                    detail: some(cell(6)),
                });
                (cell(2), day.now - 20 * DAY, vec![], links(cell(7)), body)
            }
            "media" => {
                let body = ItemBody::Media(Media {
                    blob: format!("{}.webp", cell(1)),
                    mime: "image/webp".into(),
                    width: 1600,
                    height: 1200,
                    caption: cell(6).into(),
                    palette: vec!["#c9a36a".into()],
                    album: some(cell(4)),
                    place: some(cell(5)),
                    duration_ms: None,
                });
                (cell(2), moment(day, cell(3)), vec![], vec![], body)
            }
            "metric" => {
                let points: Vec<_> = series(cell(1))
                    .into_iter()
                    .enumerate()
                    .map(|(i, value)| Point {
                        at_ms: moment(day, &format!("{} 00:00", i as i64 - 89)),
                        value,
                    })
                    .collect();
                let body = ItemBody::Metric(Metric {
                    unit: match cell(3) {
                        "count" => Unit::Count,
                        "percent" => Unit::Percent,
                        "usd" => Unit::Currency { code: "USD".into() },
                        "hours" => Unit::Hours,
                        "rating" => Unit::Rating { out_of: 5 },
                        other => panic!("{other}"),
                    },
                    points,
                    step_ms: DAY,
                    goal: cell(5).parse().ok(),
                    higher_is_better: true,
                    rollup: match cell(4) {
                        "sum" => Rollup::Sum,
                        "mean" => Rollup::Mean,
                        "last" => Rollup::Last,
                        other => panic!("{other}"),
                    },
                    story: some(cell(6)),
                });
                (cell(2), day.now, tags(cell(7)), vec![], body)
            }
            other => panic!("{other}"),
        };
        items.push(Item {
            id: cell(1).into(),
            title: title.into(),
            created_ms: at,
            updated_ms: at,
            tags: tag,
            links: link,
            sample: true,
            body,
        });
    }
    items
}

/// Ninety days ending today, shaped like the stories in SAMPLE_WORLD.md.
fn series(id: &str) -> Vec<f64> {
    let wobble = |i: i64, by: f64| ((i * 37 + 11).rem_euclid(17) as f64 / 8.0 - 1.0) * by;
    (0..90)
        .map(|i: i64| {
            let ago = 89 - i;
            let weekday = (i + 1).rem_euclid(7);
            match id {
                "metric-preorders" | "metric-revenue" => {
                    let orders = match ago {
                        12 => 41.0,
                        11 => 24.0,
                        10 => 17.0,
                        5 | 6 => 2.0,
                        _ => (1.0 + i as f64 / 11.0 + wobble(i, 1.6)).max(0.0).round(),
                    };
                    if id == "metric-revenue" {
                        orders * 240.0
                    } else {
                        orders
                    }
                }
                "metric-visits" => match ago {
                    12 => 2_940.0,
                    11 => 1_610.0,
                    _ => {
                        let base = if ago < 12 { 620.0 } else { 240.0 };
                        (base + wobble(i, 60.0)).round()
                    }
                },
                "metric-conversion" => match ago {
                    5 | 6 => 0.4,
                    _ => ((2.1 + wobble(i, 0.3)) * 10.0).round() / 10.0,
                },
                "metric-subscribers" => (1_900.0 + i as f64 * 9.0 + wobble(i, 2.0)).round(),
                "metric-sleep" => {
                    let slip = if ago < 10 {
                        (10 - ago) as f64 * 0.14
                    } else {
                        0.0
                    };
                    ((7.6 - slip + wobble(i, 0.3)) * 10.0).round() / 10.0
                }
                "metric-focus" => {
                    let by_day = [1.6, 3.9, 4.8, 4.6, 3.6, 0.8, 0.5];
                    ((by_day[weekday as usize] + wobble(i, 0.3)) * 10.0).round() / 10.0
                }
                "metric-rating" => ((4.8 + wobble(i, 0.1)) * 10.0).round() / 10.0,
                other => panic!("{other}"),
            }
        })
        .collect()
}
