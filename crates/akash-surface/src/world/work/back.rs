//! What someone finds who comes back to their code: since when they were away, where they
//! stopped, and what needs them.
//!
//! It stands beside the code, which is as they left it, with the caret where it was. So
//! typing goes on at once.

use akash_proto::Need;
use leptos::{either::Either, prelude::*};

use super::{
    super::state::{Key, World},
    away::{Break, now},
    head::stay,
    last::Found,
    state::{Area, File, State, Work},
    text::Target,
};
use crate::canvas::cards::format::Clock;

/// Welcomes whoever comes back in the file they left, once for each break.
pub fn meet(area: Area) {
    type Met = (Option<File>, Option<(Key, Break)>);
    Effect::new(move |met: Option<Met>| {
        let met = met.unwrap_or_default();
        let break_in = area.away.from.get().zip(area.away.gone.get());
        // From the first key on they may go to other files, and these say nothing of it.
        let is_here = break_in.is_some_and(|(_, gone)| gone.came_ms.is_some());
        if is_here && met.1 == break_in {
            return met;
        }
        let file = break_in.and_then(|(place, _)| {
            let current = area.work(area.world.place(place)?).current;
            match is_here {
                true => current.get_untracked(),
                false => current.get(),
            }
        });
        if (file, break_in) == met {
            return met;
        }
        if let Some(before) = met.0.filter(|before| Some(*before) != file) {
            before.go_on();
        }
        if let Some((file, (_, gone))) = file.zip(break_in) {
            if file.state.get() != State::Ready {
                return Met::default();
            }
            file.welcome(gone);
        }
        (file, break_in)
    });
}

/// "You were away from 18:48 to 22:28. You stopped on line 12, and what you changed last is
/// marked."
#[component]
pub fn Returned(work: Work, file: File) -> impl IntoView {
    let world = work.area.world;
    let away = Memo::new(move |_| Some(away(file.draft.back.get()?, &clock(world))));
    let stopped = Memo::new(move |_| {
        let (gone, found) = file.draft.back.get().zip(file.draft.marked.get())?;
        Some((found.stopped, stopped(&found, gone.left_ms, &clock(world))))
    });
    let head = Memo::new(move |_| file.span.get().head.line);
    let to = move |line: usize| {
        let target = Target {
            line: line as u32 + 1,
            column: None,
            length: 0,
        };
        work.open(&file.path.get_value(), Some(target));
    };
    let stopped = move || {
        let (line, rest) = stopped.get()?;
        let named = format!("line {}", line + 1);
        let named = match head.get() == line {
            true => Either::Left(named),
            false => Either::Right(view! {
                <button class="link word" on:mousedown=stay on:click=move |_| to(line)>
                    {named}
                </button>
            }),
        };
        Some(view! { " You stopped on " {named} {rest} })
    };
    let has_stopped = move || file.draft.marked.with(Option::is_some);
    // The list beside the code says since when they were away.
    let is_said = move || work.area.needed.had.get();
    move || {
        let is_back = away.with(Option::is_some) && (has_stopped() || !is_said());
        let away = move || (!is_said()).then(|| away.get());
        is_back.then(|| view! { <p class="w-work-returned">{away} {stopped}</p> })
    }
}

pub fn clock(world: World) -> Clock {
    // The one of the window goes on every half a minute, and stands still while the computer
    // sleeps.
    world.shell.now_ms.track();
    Clock {
        now_ms: now(),
        offset_min: world.shell.offset_min,
    }
}

/// "You were away from 18:48 to 22:28."
pub fn away(gone: Break, clock: &Clock) -> String {
    let left = gone.left_ms;
    let Some(came) = gone.came_ms else {
        return format!("You've been away since {}.", since(left, clock));
    };
    let (from, to) = match clock.days_away(left) == clock.days_away(came) {
        true => (clock.exact(left), clock.exact(came)),
        false => (format!("{},", dated(left, clock)), dated(came, clock)),
    };
    format!("You were away from {from} to {to}.")
}

/// What follows on "You stopped on line 12". The day is only news if it isn't the one they
/// left on.
fn stopped(found: &Found, left_ms: i64, clock: &Clock) -> String {
    let is_known = found.at_ms > 0;
    let is_news = is_known && clock.days_away(found.at_ms) != clock.days_away(left_ms);
    let when = if is_news {
        format!(", {}", when(found.at_ms, clock))
    } else {
        String::new()
    };
    format!("{when}, and what you changed last is marked.")
}

/// Why the list is in this order. It is the one of `F8`.
pub fn order<'a>(mut needs: impl Iterator<Item = &'a Need> + Clone) -> Option<&'static str> {
    let has_deadline = needs.clone().any(|need| need.by_ms.is_some());
    let first = needs.next()?.holds_up.len();
    let second = needs.next()?.holds_up.len();
    let has_more = first != second || needs.any(|need| need.holds_up.len() != first);
    Some(match (has_deadline, has_more) {
        (true, true) => "Deadlines come first, then what most agents wait for, then the oldest.",
        (true, false) => "Deadlines come first, then the oldest.",
        (false, true) => "What most agents wait for comes first, then the oldest.",
        (false, false) => "The oldest first.",
    })
}

/// "Waiting since 07:48. Until 09:20." or "3 agents wait for this, the first since 07:48."
pub fn waits(need: &Need, clock: &Clock) -> String {
    let since = since(need.since_ms, clock);
    let waits = match need.holds_up.len() {
        0 | 1 => format!("Waiting since {since}."),
        many => format!("{many} agents wait for this, the first since {since}."),
    };
    match need.by_ms {
        Some(by) => format!("{waits} Until {}.", clock.listed(by)),
        None => waits,
    }
}

/// "yesterday at 18:52", as in the answer to "Where did I stop yesterday?".
fn when(ms: i64, clock: &Clock) -> String {
    let on = match clock.days_away(ms) {
        0 | -1 => "",
        _ => "on ",
    };
    format!("{on}{} at {}", day(ms, clock), clock.exact(ms))
}

/// "18:48", or "yesterday, 18:48".
pub fn since(ms: i64, clock: &Clock) -> String {
    match clock.days_away(ms) {
        0 => clock.exact(ms),
        _ => dated(ms, clock),
    }
}

/// "yesterday, 18:52"
fn dated(ms: i64, clock: &Clock) -> String {
    format!("{}, {}", day(ms, clock), clock.exact(ms))
}

/// "today", "yesterday", "Friday", and from a week on "20 December".
pub fn day(ms: i64, clock: &Clock) -> String {
    match clock.days_away(ms) {
        0 => "today".into(),
        -1 => "yesterday".into(),
        -6..=-2 => clock.weekday(ms).into(),
        _ => {
            let (date, month) = clock.date(ms);
            format!("{date} {month}")
        }
    }
}

#[cfg(test)]
mod tests {
    use akash_proto::{NeedFrom, RunId};

    use super::super::text::{How, Spot, Text};
    use super::*;

    const MINUTE: i64 = 60_000;
    const HOUR: i64 = 60 * MINUTE;
    const DAY: i64 = 24 * HOUR;
    /// Tuesday, 3 February 2026, 00:00 where someone is two hours ahead of UTC.
    const TUESDAY: i64 = 1_770_076_800_000 - 2 * HOUR;

    fn clock(now_ms: i64) -> Clock {
        Clock {
            now_ms,
            offset_min: 120,
        }
    }

    fn at(hour: i64, minute: i64) -> i64 {
        TUESDAY + hour * HOUR + minute * MINUTE
    }

    #[test]
    fn what_was_changed_last_is_marked_until_someone_types_again() {
        let owner = Owner::new();
        owner.set();
        let file = File::new(1, "src/board.rs");
        let add = |line| {
            let spot = Spot::new(line, 1);
            file.write(spot, spot, "x", How::Typed);
        };
        let marked = || {
            let marked = file.draft.marked.get_untracked();
            marked.map(|found| (found.lines, found.stopped))
        };
        let gone = Break {
            left_ms: at(18, 48),
            came_ms: None,
        };
        file.begin(Text::new("a\nb\nc\n"));
        file.welcome(gone);
        assert_eq!(
            (file.draft.back.get_untracked(), marked()),
            (Some(gone), None)
        );

        add(1);
        assert_eq!(file.draft.back.get_untracked(), None);
        file.welcome(gone);
        assert_eq!(marked(), Some((vec![1], 1)));
        add(2);
        assert_eq!((file.draft.back.get_untracked(), marked()), (None, None));
    }

    #[test]
    fn a_break_names_the_days_only_if_there_are_two() {
        let said = |left_ms, came_ms, now| away(Break { left_ms, came_ms }, &clock(now));
        let (left, came) = (at(18, 48), at(22, 28));
        assert_eq!(
            said(left, Some(came), came),
            "You were away from 18:48 to 22:28."
        );
        // Whoever goes on past midnight still reads the same.
        assert_eq!(
            said(left, Some(came), at(24, 10)),
            "You were away from 18:48 to 22:28."
        );
        assert_eq!(said(left, None, came), "You've been away since 18:48.");
        assert_eq!(
            said(left - DAY, None, at(9, 2)),
            "You've been away since yesterday, 18:48."
        );
        assert_eq!(
            said(left - DAY, Some(at(9, 2)), at(9, 2)),
            "You were away from yesterday, 18:48, to today, 09:02."
        );
        assert_eq!(
            said(left - 4 * DAY, Some(at(9, 2)), at(9, 2)),
            "You were away from Friday, 18:48, to today, 09:02."
        );
        assert_eq!(
            said(left - 40 * DAY, Some(at(9, 2)), at(9, 2)),
            "You were away from 25 December, 18:48, to today, 09:02."
        );
    }

    #[test]
    fn where_someone_stopped_says_when_only_if_it_is_news() {
        let clock = clock(at(9, 2));
        let left_ms = at(18, 52) - DAY;
        let said = |at_ms| {
            let (lines, stopped) = (vec![11], 11);
            let found = Found {
                lines,
                stopped,
                at_ms,
            };
            super::stopped(&found, left_ms, &clock)
        };
        assert_eq!(
            said(left_ms - HOUR),
            ", and what you changed last is marked."
        );
        assert_eq!(said(0), ", and what you changed last is marked.");
        assert_eq!(
            said(left_ms - 3 * DAY),
            ", on Friday at 18:52, and what you changed last is marked."
        );
        assert_eq!(when(left_ms, &clock), "yesterday at 18:52");
        assert_eq!(when(at(9, 1), &clock), "today at 09:01");
        assert_eq!(when(left_ms - 33 * DAY, &clock), "on 31 December at 18:52");
    }

    #[test]
    fn the_order_has_a_reason_that_is_true() {
        let need = |holds_up: usize, by_ms| Need {
            id: "need".into(),
            asks: "Kite asks: “Which one?”".into(),
            since_ms: at(7, 48),
            by_ms,
            holds_up: vec!["Kite".into(); holds_up],
            from: NeedFrom::Run {
                run: RunId("kite".into()),
            },
            offers: Vec::new(),
        };
        let order = |needs: &[Need]| super::order(needs.iter());
        let (question, result) = (need(1, None), need(0, None));
        let urgent = need(0, Some(at(9, 20)));
        assert_eq!(order(std::slice::from_ref(&question)), None);
        assert_eq!(
            order(&[result.clone(), result.clone()]),
            Some("The oldest first.")
        );
        assert_eq!(
            order(&[question.clone(), result]),
            Some("What most agents wait for comes first, then the oldest.")
        );
        assert_eq!(
            order(&[question.clone(), question.clone()]),
            Some("The oldest first.")
        );
        assert_eq!(
            order(&[question.clone(), question.clone(), need(0, None)]),
            Some("What most agents wait for comes first, then the oldest.")
        );
        assert_eq!(
            order(&[urgent.clone(), question.clone()]),
            Some("Deadlines come first, then what most agents wait for, then the oldest.")
        );
        assert_eq!(
            order(&[urgent.clone(), need(0, None)]),
            Some("Deadlines come first, then the oldest.")
        );

        let clock = clock(at(9, 2));
        assert_eq!(waits(&question, &clock), "Waiting since 07:48.");
        assert_eq!(waits(&urgent, &clock), "Waiting since 07:48. Until 09:20.");
        assert_eq!(
            waits(&need(3, None), &clock),
            "3 agents wait for this, the first since 07:48."
        );
    }
}
