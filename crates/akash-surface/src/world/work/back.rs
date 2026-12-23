//! What someone finds who comes back to their code: since when they were away, where they
//! stopped, and what needs them.
//!
//! It stands beside the code, which is as they left it, with the caret where it was. So
//! typing goes on at once.

use akash_proto::Need;

use super::{away::Break, last::Found};
use crate::canvas::cards::format::Clock;

/// "You were away from 18:48 to 22:28."
fn away(gone: Break, clock: &Clock) -> String {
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
fn order(needs: &[Need]) -> Option<&'static str> {
    if needs.len() < 2 {
        None
    } else if needs.iter().any(|need| need.by_ms.is_some()) {
        Some("Deadlines come first, then what most agents wait for, then the oldest.")
    } else if needs.iter().any(|need| !need.holds_up.is_empty()) {
        Some("What most agents wait for comes first, then the oldest.")
    } else {
        Some("The oldest first.")
    }
}

/// "Waiting since 07:48. Until 09:20."
fn waits(need: &Need, clock: &Clock) -> String {
    let since = since(need.since_ms, clock);
    match need.by_ms {
        Some(by) => format!("Waiting since {since}. Until {}.", clock.listed(by)),
        None => format!("Waiting since {since}."),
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

fn since(ms: i64, clock: &Clock) -> String {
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
fn day(ms: i64, clock: &Clock) -> String {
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
            order(&[urgent.clone(), question.clone()]),
            Some("Deadlines come first, then what most agents wait for, then the oldest.")
        );

        let clock = clock(at(9, 2));
        assert_eq!(waits(&question, &clock), "Waiting since 07:48.");
        assert_eq!(waits(&urgent, &clock), "Waiting since 07:48. Until 09:20.");
    }
}
