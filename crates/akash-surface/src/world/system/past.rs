//! What changed, in words: the days of the list, why a change can't be taken back any more,
//! and what can be pressed at it. Nothing in here knows the window or the service.

use akash_proto::{Actor, HISTORY_DAYS, HistoryTarget, ItemKind, PastChange, Since};

use crate::canvas::cards::format::Clock;

/// "at 09:04", "yesterday at 09:04", "on Monday", "on 20 December".
pub fn when(clock: &Clock, ms: i64) -> String {
    match clock.days_away(ms) {
        0 => format!("at {}", clock.exact(ms)),
        -1 => format!("yesterday at {}", clock.exact(ms)),
        _ => format!("on {}", day(clock, ms)),
    }
}

/// "Today", "Yesterday", "Monday", and from a week on "20 December".
pub fn day(clock: &Clock, ms: i64) -> String {
    match clock.days_away(ms) {
        -6..=0 => clock.named(ms).into(),
        _ => {
            let (date, month) = clock.date(ms);
            format!("{date} {month}")
        }
    }
}

/// What each day has of a list. The days stay in its order.
pub fn days<T: Clone>(
    list: &[T],
    at_ms: impl Fn(&T) -> i64,
    clock: &Clock,
) -> Vec<(String, Vec<T>)> {
    let mut days: Vec<(String, Vec<T>)> = Vec::new();
    for one in list {
        let day = day(clock, at_ms(one));
        match days.last_mut() {
            Some((last, its)) if *last == day => its.push(one.clone()),
            _ => days.push((day, vec![one.clone()])),
        }
    }
    days
}

/// A line of the list: "You deleted Lease draft." What is said about a setting stands for
/// itself: "Text size is now 18."
pub fn told(change: &PastChange) -> String {
    let sentence = change.sentence.as_str();
    let is_setting = matches!(change.target, HistoryTarget::Setting { .. });
    if is_setting && !sentence.starts_with("Changed ") {
        return closed(sentence);
    }
    let who = match change.by {
        Actor::Person => "You",
        Actor::Terminal => "The terminal",
        Actor::Agent { .. } => "An agent",
        Actor::AkashOs => "AkashOS",
    };
    let mut letters = sentence.chars();
    let first = letters.next().into_iter().flat_map(char::to_lowercase);
    closed(&format!(
        "{who} {}{}",
        first.collect::<String>(),
        letters.as_str()
    ))
}

/// With a full stop, unless it ends with a name that has one: "You deleted What now?"
pub fn closed(sentence: &str) -> String {
    let stop = if sentence.ends_with(['.', '!', '?', '…']) {
        ""
    } else {
        "."
    };
    format!("{sentence}{stop}")
}

/// Behind a change: how long a deleted thing is kept, or what became of the change. The
/// second is why it can't be undone.
pub fn state(change: &PastChange, clock: &Clock) -> Option<String> {
    let when = |ms| when(clock, ms);
    Some(match change.since {
        None => format!("Kept until {}.", day_of(clock, change.bin_until_ms?)),
        Some(Since::Undone { at_ms, .. }) if change.removed => format!("Put back {}.", when(at_ms)),
        Some(Since::Undone { at_ms, .. }) => format!("Undone {}.", when(at_ms)),
        Some(Since::Changed {
            at_ms: Some(at_ms),
            removed,
        }) => {
            let what = if removed { "Deleted" } else { "Changed again" };
            format!("{what} {}.", when(at_ms))
        }
        Some(Since::Changed { at_ms: None, .. }) => "Changed again since.".into(),
    })
}

fn day_of(clock: &Clock, ms: i64) -> String {
    let (date, month) = clock.date(ms);
    format!("{date} {month}")
}

/// What can be pressed at a change, and the number of the change that is undone then. For
/// one that is undone already, that is its undo.
pub fn way_back(change: &PastChange) -> Option<(&'static str, u64)> {
    match change.since {
        None if change.removed => Some((put_back(&change.target), change.seq)),
        None => Some(("Undo this", change.seq)),
        Some(Since::Undone { by, .. }) => {
            let label = match change.target {
                HistoryTarget::Pin { .. } if change.removed => "Unpin it again",
                _ if change.removed => "Delete it again",
                _ => "Bring it back",
            };
            by.map(|by| (label, by))
        }
        Some(Since::Changed { .. }) => None,
    }
}

/// Says what kind of thing comes back, and where it will be.
fn put_back(target: &HistoryTarget) -> &'static str {
    let kind = match target {
        HistoryTarget::Item { kind, .. } => kind,
        HistoryTarget::Pin { .. } => return "Pin it again",
        _ => return "Put it back",
    };
    match kind {
        ItemKind::Email => "Put it back in your mail",
        ItemKind::Note => "Put it back in your notes",
        ItemKind::Metric => "Put it back in your numbers",
        ItemKind::Media => "Put it back in your pictures",
        ItemKind::Todo => "Put it back in your tasks",
        ItemKind::File => "Put it back in your files",
        ItemKind::Event => "Put it back in your calendar",
    }
}

/// Below the last line: how far back the list goes.
pub fn end(complete_after_ms: Option<i64>, clock: &Clock) -> String {
    match complete_after_ms {
        Some(ms) => {
            let since = when(clock, ms);
            let since = since.strip_prefix("on ").unwrap_or(&since);
            format!("That's everything since {since}. Older changes had to go, to make room.")
        }
        None => format!("That's everything from the last {HISTORY_DAYS} days."),
    }
}

/// In place of the list, when there is nothing in it.
pub fn nothing(bin: bool, words: &str) -> String {
    match (words.trim(), bin) {
        ("", true) => "Nothing is deleted.".into(),
        ("", false) => "Nothing yet.".into(),
        (words, true) => format!("Nothing called “{words}” is deleted."),
        (words, false) => format!("No change says “{words}”."),
    }
}

#[cfg(test)]
mod tests {
    use akash_proto::RecordedSetting;

    use super::*;

    const HOUR: i64 = 3_600_000;
    const DAY: i64 = 24 * HOUR;
    /// Wednesday 23 December 2026, 14:00, an hour ahead of Greenwich.
    const CLOCK: Clock = Clock {
        now_ms: 20_810 * DAY + 13 * HOUR,
        offset_min: 60,
    };

    fn change(seq: u64, ago: i64) -> PastChange {
        PastChange {
            seq,
            at_ms: CLOCK.now_ms - ago,
            by: Actor::Person,
            sentence: "Changed Lease draft".into(),
            name: Some("Lease draft".into()),
            target: HistoryTarget::Item {
                id: "lease".into(),
                kind: ItemKind::Note,
            },
            can_undo: true,
            removed: false,
            since: None,
            undoes: None,
            bin_until_ms: None,
        }
    }

    #[test]
    fn a_moment_is_said_the_way_a_person_would() {
        for (ago, said) in [
            (HOUR, "at 13:00"),
            (14 * HOUR, "at 00:00"),
            (14 * HOUR + 60_000, "yesterday at 23:59"),
            (2 * DAY, "on Monday"),
            (6 * DAY, "on Thursday"),
            (7 * DAY, "on 16 December"),
        ] {
            assert_eq!(when(&CLOCK, CLOCK.now_ms - ago), said);
        }
    }

    #[test]
    fn each_day_stands_above_its_changes_once() {
        let changes = [
            change(4, HOUR),
            change(3, 2 * HOUR),
            change(2, DAY),
            change(1, 9 * DAY),
        ];
        let days = days(&changes, |change| change.at_ms, &CLOCK);
        let found = days.iter().map(|(day, changes)| {
            let numbers: Vec<_> = changes.iter().map(|change| change.seq).collect();
            (day.as_str(), numbers)
        });
        assert_eq!(
            found.collect::<Vec<_>>(),
            [
                ("Today", vec![4, 3]),
                ("Yesterday", vec![2]),
                ("14 December", vec![1])
            ]
        );
    }

    #[test]
    fn a_line_says_who_did_it_unless_it_is_about_a_setting() {
        let item = change(1, 0).target;
        let setting = HistoryTarget::Setting {
            setting: RecordedSetting::TextSize,
        };
        for (by, target, sentence, line) in [
            (Actor::Person, &item, "Deleted Rent", "You deleted Rent."),
            (Actor::Person, &item, "Deleted Rent?", "You deleted Rent?"),
            (
                Actor::Terminal,
                &item,
                "Changed Rent",
                "The terminal changed Rent.",
            ),
            (Actor::AkashOs, &item, "Added Rent", "AkashOS added Rent."),
            (
                Actor::Person,
                &setting,
                "Text size is now 18. It was 15",
                "Text size is now 18. It was 15.",
            ),
            (
                Actor::Person,
                &setting,
                "Changed your name",
                "You changed your name.",
            ),
        ] {
            let change = PastChange {
                by,
                target: target.clone(),
                sentence: sentence.into(),
                ..change(1, 0)
            };
            assert_eq!(told(&change), line);
        }
    }

    #[test]
    fn a_change_says_what_became_of_it_and_offers_only_what_works() {
        let at_ms = CLOCK.now_ms - HOUR;
        let undone = |by| Some(Since::Undone { at_ms, by });
        let changed = |at_ms, removed| Some(Since::Changed { at_ms, removed });
        for (since, removed, said, offered) in [
            (None, false, None, Some(("Undo this", 5))),
            (None, true, None, Some(("Put it back in your notes", 5))),
            (
                undone(Some(8)),
                false,
                Some("Undone at 13:00."),
                Some(("Bring it back", 8)),
            ),
            (
                undone(Some(8)),
                true,
                Some("Put back at 13:00."),
                Some(("Delete it again", 8)),
            ),
            (undone(None), false, Some("Undone at 13:00."), None),
            (
                changed(Some(at_ms), false),
                false,
                Some("Changed again at 13:00."),
                None,
            ),
            (
                changed(Some(at_ms), true),
                false,
                Some("Deleted at 13:00."),
                None,
            ),
            (
                changed(None, false),
                false,
                Some("Changed again since."),
                None,
            ),
        ] {
            let change = PastChange {
                can_undo: since.is_none(),
                since,
                removed,
                ..change(5, DAY)
            };
            assert_eq!(state(&change, &CLOCK).as_deref(), said);
            assert_eq!(way_back(&change), offered);
        }
        let deleted = PastChange {
            removed: true,
            bin_until_ms: Some(CLOCK.now_ms + 30 * DAY),
            ..change(5, 0)
        };
        assert_eq!(
            state(&deleted, &CLOCK).as_deref(),
            Some("Kept until 22 January.")
        );
    }

    #[test]
    fn the_end_of_the_list_admits_what_had_to_go() {
        assert_eq!(
            end(None, &CLOCK),
            "That's everything from the last 30 days."
        );
        assert_eq!(
            end(Some(CLOCK.now_ms - 9 * DAY), &CLOCK),
            "That's everything since 14 December. Older changes had to go, to make room."
        );
    }
}
