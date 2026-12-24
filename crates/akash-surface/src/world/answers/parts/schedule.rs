//! What is on. Every day has a line with the same hours, and everything on it a row of its
//! own, so no words ever stand on others. A stroke is as long as something takes, and its
//! words begin where it begins.

use leptos::{html, prelude::*};

use super::{Head, Heading, stops};
use crate::world::answers::{Here, Way};

/// Days that share their hours. A place on a line is a share of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// How many hours a line has. Without any there are only the words.
    pub hours: usize,
    /// Those that are named above the lines.
    pub named: Vec<(f64, String)>,
    pub dates: Vec<Date>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Date {
    /// Its midnight.
    pub at_ms: i64,
    /// Its name and its date, unless the answer says them above.
    pub named: Option<[String; 2]>,
    /// Where the present is.
    pub now: Option<f64>,
    pub on: Vec<Stretch>,
}

/// Something that is on, or the part of it on one day.
#[derive(Debug, Clone, PartialEq)]
pub struct Stretch {
    pub id: String,
    pub way: Way,
    /// Nothing if it is the name of the whole answer.
    pub name: Option<String>,
    pub when: String,
    pub place: Option<String>,
    /// What else is known about it, a line each.
    pub more: Vec<String>,
    pub from: f64,
    pub to: f64,
    /// How much of it is over.
    pub passed: f64,
    /// Where nothing is on before it, and how long.
    pub before: Option<(f64, String)>,
}

/// So many days are shown at first that the whole answer is seen at its reading size, where
/// there is this much height between the bars. `rows` is what is on each of them.
fn at_first(height: f64, rows: &[usize]) -> usize {
    // What the answer has above and below its days, one of their rows, and what is between
    // two days. The styles bring them closer together in a window up to 865 pixels high.
    let (around, row, day) = if height <= 719.0 {
        (276.0, 57.0, 8.0)
    } else {
        (298.0, 61.0, 16.0)
    };
    let room = (height - around).clamp(4.0 * row, 12.0 * row);
    let mut high = -day;
    let fitting = rows.iter().take_while(|more| {
        high += day + **more as f64 * row;
        high <= room
    });
    let days = fitting.count().max(1).min(rows.len());
    // One or two rows more are no reason for a button.
    if rows[days..].iter().sum::<usize>() <= 2 {
        rows.len()
    } else {
        days
    }
}

fn share(of: f64) -> String {
    format!("{of:.4}")
}

/// How much room its words want, in letters. Long ones break before they leave their stroke.
/// The only words of an opened appointment stay in one line.
fn least(one: &Stretch) -> usize {
    let length = |text: &str| text.chars().count();
    let place = one.place.as_deref().map_or(0, |place| length(place) + 1);
    let lines = one.name.iter().chain(&one.more).map(|line| length(line));
    let widest = lines.max().unwrap_or(0).max(length(&one.when) + place);
    widest.min(if one.name.is_some() { 32 } else { 60 })
}

/// Closer to the present than this an hour is not named, in a wide answer and in a narrow one.
const NEAR: [f64; 2] = [0.07, 0.13];

fn scale(plan: &Plan) -> impl IntoView + use<> {
    let now = plan.dates.iter().find_map(|date| date.now);
    let hours = plan.named.iter().map(|(at, name)| {
        let far = now.map_or(1.0, |now| (at - now).abs());
        let (is_first, is_last, is_near) = (*at <= 0.0, *at >= 1.0, far < NEAR[1]);
        (far >= NEAR[0]).then(|| {
            view! {
                <span
                    class="at"
                    class:from=is_first
                    class:to=is_last
                    data-near=is_near.then_some("")
                    style=("--at", share(*at))
                >
                    {name.clone()}
                </span>
            }
        })
    });
    view! {
        {hours.collect_view()}
        {now.map(|now| view! { <span class="at value" style=("--at", share(now))>"Now"</span> })}
    }
}

#[component]
pub fn Schedule(head: Head, #[prop(into)] plan: Signal<Plan>) -> impl IntoView {
    let here = Here::expect();
    let root = NodeRef::<html::Section>::new();
    let plan = Memo::new(move |_| plan.get());
    let most = plan.with_untracked(|plan| {
        let rows: Vec<usize> = plan.dates.iter().map(|date| date.on.len()).collect();
        at_first(here.world.view.screen().h, &rows)
    });
    let all = RwSignal::new(false);
    let dates = Memo::new(move |_| {
        let most = if all.get() { usize::MAX } else { most };
        plan.with(|plan| plan.dates.iter().take(most).cloned().collect::<Vec<_>>())
    });
    let left = move || {
        let rest = |plan: &Plan| plan.dates.iter().skip(most).map(|date| date.on.len()).sum();
        if all.get() { 0 } else { plan.with(rest) }
    };
    // The one row `Tab` leads to: where the keys were last, or else what isn't over yet.
    let last = RwSignal::new(None::<(i64, String)>);
    let stop = Memo::new(move |_| {
        let was = last.get();
        dates.with(|dates| {
            let each = |date: &Date| {
                let at = date.at_ms;
                let row = move |one: &Stretch| ((at, one.id.clone()), one.passed >= 1.0);
                date.on.iter().map(row).collect::<Vec<_>>()
            };
            let rows: Vec<_> = dates.iter().flat_map(each).collect();
            let was = was.filter(|was| rows.iter().any(|(row, _)| row == was));
            let next = rows.iter().find(|(_, over)| !over).or(rows.first());
            was.or_else(|| next.map(|(row, _)| row.clone()))
        })
    });

    // Its words change with the time, and whatever has the focus stays.
    let row = move |at: i64, first: Stretch| {
        let key = (at, first.id.clone());
        let (id, way) = (first.id.clone(), first.way.clone());
        let field = stops::name(&format!("{at}-{id}"));
        let is_named = first.name.is_some();
        let own = key.clone();
        let one = Memo::new(move |_| {
            dates.with(|dates| {
                let date = dates.iter().find(|date| date.at_ms == own.0);
                let one = date.and_then(|date| date.on.iter().find(|one| one.id == own.1));
                one.unwrap_or(&first).clone()
            })
        });
        let own = key.clone();
        let tab = move || {
            if stop.get().as_ref() == Some(&own) {
                "0"
            } else {
                "-1"
            }
        };
        let name = is_named.then(|| {
            let (kind, target) = way.named();
            view! {
                <button
                    type="button"
                    class="link"
                    data-testid="drill"
                    data-field=field
                    data-to=kind
                    data-item-id=target
                    tabindex=tab
                    on:click=move |_| here.follow(way.clone())
                >
                    {move || one.with(|one| one.name.clone())}
                </button>
            }
        });
        let before = move || {
            let before = one.with(|one| one.before.clone());
            before.map(|(since, words)| {
                view! {
                    <span style=("--since", share(since))>
                        <span>{words}</span>
                    </span>
                }
            })
        };
        let more = move || {
            let more = one.with(|one| one.more.clone()).into_iter();
            more.map(|line| view! { <p>{line}</p> }).collect_view()
        };
        view! {
            <li
                data-testid="item"
                data-item-id=id
                data-over=move || one.with(|one| one.passed >= 1.0).then_some("")
                style=("--from", move || share(one.with(|one| one.from)))
                style=("--long", move || share(one.with(|one| one.to - one.from)))
                style=("--passed", move || share(one.with(|one| one.passed)))
                style=("--least", move || one.with(least).to_string())
                on:focusin=move |_| last.set(Some(key.clone()))
            >
                <span class="before">{before}</span>
                <div class="words">
                    {name}
                    <p>
                        <b>{move || one.with(|one| one.when.clone())}</b>
                        {move || one.with(|one| one.place.clone())}
                    </p>
                    {more}
                </div>
                <i class="stretch" aria-hidden="true"></i>
            </li>
        }
    };

    // Days in which something begins or ends stay the same nodes, too.
    let date = move |first: Date| {
        let at = first.at_ms;
        let date = Memo::new(move |_| {
            dates.with(|dates| {
                let date = dates.iter().find(|date| date.at_ms == at);
                date.unwrap_or(&first).clone()
            })
        });
        let named = move || {
            date.with(|date| date.named.clone()).map(|[name, day]| {
                view! {
                    <h4 class="date-of">
                        <b>{name}</b>
                        " "
                        <span>{day}</span>
                    </h4>
                }
            })
        };
        view! {
            <div
                class="day-of"
                data-now=move || date.with(|date| date.now).map(|_| "")
                style=("--now", move || date.with(|date| date.now).map(share))
            >
                {named}
                <ol>
                    <For
                        each=move || date.with(|date| date.on.clone())
                        key=|one| one.id.clone()
                        children=move |one| row(at, one)
                    />
                </ol>
            </div>
        }
    };
    let more = move |_| {
        let next = plan.with_untracked(|plan| {
            let date = plan.dates.get(most)?;
            Some(format!("{}-{}", date.at_ms, date.on.first()?.id))
        });
        all.set(true);
        // The keys go on with the first of them, once it is there.
        if let Some((list, id)) = root.get_untracked().zip(next) {
            request_animation_frame(move || stops::go_to(&list, &id));
        }
    };
    let rest = move || {
        let left = left();
        (left > 0).then(|| {
            view! {
                <p class="rest">
                    <button type="button" class="link" data-field="rest" on:click=more>
                        {format!("{left} more events")}
                    </button>
                </p>
            }
        })
    };
    view! {
        <section
            class="part schedule"
            node_ref=root
            data-dated=move || {
                plan.with(|plan| plan.dates.iter().any(|date| date.named.is_some())).then_some("")
            }
            data-plain=move || plan.with(|plan| plan.hours == 0).then_some("")
            style=("--hours", move || plan.with(|plan| plan.hours.to_string()))
            on:keydown=move |event| stops::go(&event, 6)
        >
            <Heading head />
            <div class="hours-of" aria-hidden="true">
                {move || plan.with(scale)}
            </div>
            <For each=move || dates.get() key=|date| date.at_ms children=date />
            {rest}
        </section>
    }
}

#[cfg(test)]
mod tests {
    use super::at_first;

    #[test]
    fn as_many_whole_days_are_shown_as_fit_the_window() {
        assert_eq!(at_first(736.0, &[2, 3, 2, 1, 4]), 2);
        assert_eq!(at_first(1276.0, &[2, 3, 2, 1, 4]), 4);
        // Six events on five days are seen whole at 1280 by 800, and at 1440 by 900.
        assert_eq!(at_first(654.0, &[2, 1, 1, 1, 1]), 5);
        assert_eq!(at_first(736.0, &[2, 1, 1, 1, 1]), 5);
        // A day is never shown in part.
        assert_eq!(at_first(736.0, &[9, 4]), 1);
        assert_eq!(at_first(736.0, &[6, 3, 1]), 1);
    }

    #[test]
    fn many_days_need_more_room_than_one() {
        assert_eq!(at_first(654.0, &[1; 9]), 5);
        assert_eq!(at_first(736.0, &[1; 9]), 5);
        assert_eq!(at_first(736.0, &[7]), 1);
    }

    #[test]
    fn two_rows_more_need_no_button() {
        assert_eq!(at_first(736.0, &[1; 7]), 7);
        assert_eq!(at_first(736.0, &[6, 1, 1]), 3);
        assert_eq!(at_first(736.0, &[6, 1, 1, 1, 1]), 1);
        assert_eq!(at_first(736.0, &[]), 0);
    }
}
