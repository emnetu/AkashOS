//! What changed, as the service tells it.
//!
//! One question is on its way at a time. Whatever is typed meanwhile is asked next, so an
//! answer to older words never shows.

use std::{mem, time::Duration};

use akash_proto::{History, HistoryEntry, PastChange};
use leptos::{prelude::*, task::spawn_local};

use crate::{
    live::{self, Refused},
    world::state::World,
};

/// How many changes are asked for at first, and how many more each time.
const PAGE: usize = 50;
/// As many as the service gives in one answer.
const MOST: usize = 200;
/// An answer that takes longer than this says so.
const LATE: Duration = Duration::from_millis(400);

/// Which changes someone wants to see.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    /// Only what is deleted.
    pub bin: bool,
    pub words: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    pub of: Wanted,
    /// The newest first.
    pub changes: Vec<PastChange>,
    pub next: Option<u64>,
    pub complete_after_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Need {
    Nothing,
    More,
    Anew,
}

#[derive(Clone, Copy)]
pub struct List {
    pub wanted: RwSignal<Wanted>,
    /// `None` until the first answer.
    pub found: RwSignal<Option<Found>>,
    /// Why the last question has no answer.
    pub trouble: RwSignal<Option<String>>,
    pub is_late: RwSignal<bool>,
    /// The number of the change someone is at.
    pub at: RwSignal<Option<u64>>,
    need: StoredValue<Need>,
    busy: StoredValue<bool>,
}

impl List {
    pub fn of(world: World) -> Self {
        world.lasting(|| {
            use_context().unwrap_or_else(|| {
                let list = Self {
                    wanted: RwSignal::default(),
                    found: RwSignal::new(None),
                    trouble: RwSignal::new(None),
                    is_late: RwSignal::new(false),
                    at: RwSignal::new(None),
                    need: StoredValue::new(Need::Nothing),
                    busy: StoredValue::new(false),
                };
                provide_context(list);
                list
            })
        })
    }

    /// Someone comes to see these. What was listed for something else is gone at once.
    pub fn begin(self, wanted: Wanted) {
        let is_same = |found: &Found| found.of == wanted;
        self.found
            .update(|found| *found = found.take().filter(is_same));
        self.trouble.set(None);
        self.at.set(None);
        self.wanted.set(wanted);
    }

    /// The change someone is at.
    pub fn current(self) -> Option<PastChange> {
        let at = self.at.get_untracked();
        self.found.with_untracked(|found| {
            let changes = &found.as_ref()?.changes;
            row_of(changes, at).map(|row| changes[row].clone())
        })
    }

    /// Asks again for everything that is listed.
    pub fn ask(self) {
        self.want(Need::Anew);
    }

    /// Asks for the next ones, if there are any.
    pub fn more(self) {
        let has_more = self
            .found
            .with_untracked(|found| found.as_ref().is_some_and(|found| found.next.is_some()));
        if has_more && !self.busy.get_value() {
            self.want(Need::More);
        }
    }

    /// The change so many lines further down, or up.
    pub fn turn(self, by: isize) {
        let at = self.at.get_untracked();
        let next = self.found.with_untracked(|found| {
            let changes = &found.as_ref()?.changes;
            let row = row_of(changes, at).unwrap_or_default();
            let row = row.saturating_add_signed(by).min(changes.len().max(1) - 1);
            if row + 5 > changes.len() {
                self.more();
            }
            changes.get(row).map(|change| change.seq)
        });
        self.at.set(next);
    }

    fn want(self, need: Need) {
        self.need.update_value(|before| *before = need.max(*before));
        if self.busy.get_value() {
            return;
        }
        self.busy.set_value(true);
        let late = set_timeout_with_handle(move || self.is_late.set(true), LATE);
        spawn_local(async move {
            loop {
                let need = self
                    .need
                    .try_update_value(|need| mem::replace(need, Need::Nothing));
                let Some(need @ (Need::More | Need::Anew)) = need else {
                    break;
                };
                let found = self.fetch(need).await;
                if self.need.get_value() == Need::Anew {
                    continue;
                }
                match found {
                    Ok(found) => self.take(found),
                    Err(refused) => self.trouble.set(Some(refused.message)),
                }
            }
            if let Ok(late) = late {
                late.clear();
            }
            self.is_late.set(false);
            self.busy.set_value(false);
        });
    }

    async fn fetch(self, need: Need) -> Result<Found, Refused> {
        let of = self.wanted.get_untracked();
        let known = self.found.get_untracked().filter(|found| found.of == of);
        let known = known.unwrap_or_default();
        let count = known.changes.len();
        let at = self.current().filter(|_| of.bin && count > 0);
        let (mut found, count) = match need {
            Need::More => (known, count + PAGE),
            _ => (Found::default(), count.max(PAGE)),
        };
        found.of = of;
        loop {
            let limit = (count - found.changes.len()).min(MOST);
            found.add(live::get(&address(&found.of, found.next, limit)).await?);
            if found.next.is_none() || found.changes.len() >= count {
                break;
            }
        }
        // What was just put back stays in the bin while someone is at it. The next one would
        // take its place otherwise, and pressing Enter again would put that back as well.
        if let Some(at) = at.filter(|at| found.line_of(at).is_none()) {
            let path = format!("/api/history?before={}&limit=1", at.seq + 1);
            found.keep(at.seq, live::get(&path).await?);
        }
        Ok(found)
    }

    fn take(self, found: Found) {
        let at = self.at.get_untracked();
        let at = self
            .found
            .with_untracked(|before| stay(at, before.as_ref(), &found));
        self.trouble.set(None);
        self.found.set(Some(found));
        self.at.set(at);
    }
}

impl Found {
    fn add(&mut self, history: History) {
        self.next = history.next;
        self.complete_after_ms = history.complete_after_ms;
        let changes = history.entries.into_iter();
        self.changes
            .extend(changes.map(|HistoryEntry::Change(change)| change));
    }

    /// Lists the change with this number too, if it's still known.
    fn keep(&mut self, seq: u64, history: History) {
        let changes = history.entries.into_iter();
        for HistoryEntry::Change(change) in changes {
            if change.seq == seq {
                let row = self.changes.partition_point(|other| other.seq > seq);
                self.changes.insert(row, change);
            }
        }
    }

    /// Where the change is. In the bin, that's where its thing is: deleted once more, it goes
    /// by a newer change.
    fn line_of(&self, change: &PastChange) -> Option<usize> {
        self.changes.iter().position(|other| {
            other.seq == change.seq || self.of.bin && other.target == change.target
        })
    }
}

fn address(of: &Wanted, before: Option<u64>, limit: usize) -> String {
    let mut address = format!("/api/history?without_undos=true&limit={limit}");
    if of.bin {
        address.push_str("&bin=true");
    }
    if !of.words.trim().is_empty() {
        let words = js_sys::encode_uri_component(of.words.trim());
        address.push_str(&format!("&words={words}"));
    }
    if let Some(before) = before {
        address.push_str(&format!("&before={before}"));
    }
    address
}

fn row_of(changes: &[PastChange], at: Option<u64>) -> Option<usize> {
    changes.iter().position(|change| Some(change.seq) == at)
}

/// Someone stays at their line. Once it is gone, they are at the one that took its place,
/// and at the newest one when they asked for something else.
fn stay(at: Option<u64>, before: Option<&Found>, now: &Found) -> Option<u64> {
    let before = before.filter(|before| before.of == now.of);
    let row = row_of(&now.changes, at)
        .or_else(|| {
            let before = &before?.changes;
            let row = row_of(before, at)?;
            now.line_of(&before[row]).or(Some(row))
        })
        .unwrap_or_default();
    let change = now.changes.get(row).or(now.changes.last());
    change.map(|change| change.seq)
}

#[cfg(test)]
mod tests {
    use akash_proto::{Actor, HistoryTarget, ItemKind};

    use super::*;

    fn change(seq: u64, id: &str) -> PastChange {
        PastChange {
            seq,
            at_ms: 0,
            by: Actor::Person,
            sentence: "Changed Lease draft".into(),
            name: None,
            target: HistoryTarget::Item {
                id: id.into(),
                kind: ItemKind::Note,
            },
            can_undo: true,
            removed: false,
            since: None,
            undoes: None,
            bin_until_ms: None,
        }
    }

    fn found(words: &str, numbers: &[u64]) -> Found {
        let changes = numbers.iter().map(|seq| change(*seq, "lease"));
        Found {
            of: Wanted {
                bin: false,
                words: words.into(),
            },
            changes: changes.collect(),
            ..Found::default()
        }
    }

    #[test]
    fn someone_stays_at_their_line_while_the_list_changes_around_it() {
        let before = found("", &[9, 7, 5, 3]);
        for (at, now, expected) in [
            (Some(5), found("", &[11, 9, 7, 5, 3]), Some(5)),
            (Some(5), found("lease", &[7, 5]), Some(5)),
            (Some(5), found("", &[9, 7, 3]), Some(3)),
            (Some(3), found("", &[9, 7, 5]), Some(5)),
            (Some(3), found("lease", &[9, 7]), Some(9)),
            (None, found("", &[9, 7]), Some(9)),
            (Some(9), found("", &[]), None),
        ] {
            assert_eq!(stay(at, Some(&before), &now), expected, "{at:?} {now:?}");
        }
        assert_eq!(stay(None, None, &before), Some(9));
    }

    #[test]
    fn in_the_bin_someone_stays_at_what_they_put_back() {
        let bin = |things: &[(u64, &str)]| Found {
            of: Wanted {
                bin: true,
                ..Wanted::default()
            },
            changes: things.iter().map(|(seq, id)| change(*seq, id)).collect(),
            ..Found::default()
        };
        let answer = |seq: u64, id: &str| History {
            entries: vec![HistoryEntry::Change(change(seq, id))],
            ..History::default()
        };
        let numbers = |found: &Found| -> Vec<_> { found.changes.iter().map(|c| c.seq).collect() };

        let before = bin(&[(9, "rent"), (7, "lease"), (5, "boiler")]);
        let mut now = bin(&[(9, "rent"), (5, "boiler")]);
        assert_eq!(now.line_of(&before.changes[1]), None);
        now.keep(7, answer(7, "lease"));
        assert_eq!(numbers(&now), [9, 7, 5]);
        assert_eq!(stay(Some(7), Some(&before), &now), Some(7));

        // Deleted once more, it goes by a newer change.
        let again = bin(&[(12, "lease"), (9, "rent"), (5, "boiler")]);
        assert_eq!(stay(Some(7), Some(&now), &again), Some(12));

        // For a change that is forgotten, the service gives the next older one.
        let mut now = bin(&[(9, "rent")]);
        now.keep(7, answer(5, "boiler"));
        assert_eq!(numbers(&now), [9]);
    }
}
