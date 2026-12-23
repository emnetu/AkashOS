//! What goes when the earlier versions of a project take too much room.
//!
//! What a person keeps stays, so does the newest checkpoint of the whole project, and what
//! someone looks at or goes back to. Of the others, the newest stay. One that needs too much
//! goes even when older ones still fit, so that a single large build doesn't take the way
//! back to this morning with it.

use std::{
    collections::{HashMap, HashSet},
    sync::PoisonError,
};

use crate::{
    Error, Result,
    drive::budget,
    is_look,
    seal::Name,
    store::{Row, Store, View},
    tree::Node,
};

const DAY_MS: i64 = 24 * 60 * 60 * 1_000;
const RECENT_MS: i64 = 7 * DAY_MS;
/// How much is removed in one change. Whoever saves a file meanwhile waits for one of them.
const BYTES_AT_ONCE: u64 = 16 << 20;
const PIECES_AT_ONCE: usize = 1_000;

/// How much is kept of one project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The room for all of it, and less when the drive is short. A large project can take
    /// more: one and a half times what its largest checkpoint of the last seven days needs,
    /// besides those that always stay. So there is a way back even when everything changed.
    pub bytes: u64,
    /// The number of checkpoints of the whole project, besides those that always stay.
    pub wholes: u64,
    /// The same for those of single files.
    pub files: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            bytes: 2_000_000_000,
            wholes: 1_000,
            files: 4_000,
        }
    }
}

/// From when on there can be too much again.
#[derive(Clone, Copy)]
pub(crate) struct Next {
    limits: Limits,
    /// So much can stay however short the drive is.
    floor: u64,
    count: u64,
    /// For what may only stay because it is recent.
    at_ms: i64,
}

/// About how much room a sealed piece of this size takes in the database, with its name.
/// Small ones share pages, which are two thirds full. The others have pages of their own,
/// and the size of those is a power of two.
pub(crate) fn room_for(sealed: u32) -> u64 {
    match u64::from(sealed) + 40 {
        entry @ ..=2048 => entry * 3 / 2,
        entry => (entry + 8).next_power_of_two(),
    }
}

pub(crate) fn is_too_much(store: &Store, limits: Limits, now_ms: i64) -> Result<bool> {
    let next = *store.next.lock().unwrap_or_else(PoisonError::into_inner);
    let (floor, count) = match next {
        Some(next) if next.limits == limits && now_ms < next.at_ms => (next.floor, next.count),
        _ => (0, limits.wholes.min(limits.files)),
    };
    let most = budget(limits.bytes, store.room()).max(floor);
    Ok(store.used() > most || store.count()? > count)
}

/// Lets checkpoints go if there is too much. The caller holds [`Store::saving`].
pub(crate) fn make_room(store: &Store, limits: Limits, now_ms: i64) -> Result<()> {
    while is_too_much(store, limits, now_ms)? && !let_go(store, limits, now_ms)? {}
    Ok(())
}

/// Removes the pieces that no checkpoint needs. The caller holds [`Store::saving`].
pub(crate) fn tidy(store: &Store) -> Result<()> {
    let view = store.view()?;
    let (rows, sizes) = (view.rows()?, view.sizes()?);
    let mut needs = Needs::new(&view, &sizes);
    for (_, row) in &rows {
        needs.add(row, u64::MAX)?;
    }
    let unused = needs.unused();
    drop(view);
    clear(store, &unused, since(&rows))
}

/// False when a person decided meanwhile to keep one that was about to go. Then nothing
/// happened.
fn let_go(store: &Store, limits: Limits, now_ms: i64) -> Result<bool> {
    let view = store.view()?;
    let (rows, sizes) = (view.rows()?, view.sizes()?);
    let whole = |(_, row): &&(u64, Row)| row.whole.is_some();
    let mut stay = store
        .in_use
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let newest = [rows.first(), rows.iter().find(whole)];
    stay.extend(newest.iter().flatten().map(|(number, _)| number));
    if let Some(going) = view.going()? {
        stay.extend([going.from, going.to]);
    }
    let (stay, others): (Vec<_>, Vec<_>) = rows
        .iter()
        .partition(|(number, row)| row.by_hand || stay.contains(number));

    let mut needs = Needs::new(&view, &sizes);
    let mut always = 0;
    for (_, row) in &stay {
        always += needs.add(row, u64::MAX)?.unwrap_or(0);
    }
    let largest = rows
        .iter()
        .filter(whole)
        .filter(|(_, row)| row.at_ms > now_ms - RECENT_MS)
        .max_by_key(|(_, row)| row.whole.as_ref().map(|whole| whole.inside.bytes));
    let largest = match largest {
        Some((_, row)) => Needs::new(&view, &sizes).add(row, u64::MAX)?.unwrap_or(0),
        None => 0,
    };
    let floor = largest * 3 / 2;
    let most = budget(limits.bytes, store.room())
        .saturating_sub(always)
        .max(floor);

    // Less than there may be, or every save from now on would have to make room.
    let less = |most: u64| most - most / 8;
    let mut left = less(most);
    let mut counts = [limits.wholes, limits.files].map(less);
    let mut goes = Vec::new();
    for (number, row) in others {
        let count = &mut counts[usize::from(row.whole.is_none())];
        let needed = match *count {
            0 => None,
            _ => needs.add(row, left)?,
        };
        match needed {
            Some(bytes) => {
                left -= bytes;
                *count -= 1;
            }
            None => goes.push((*number, row)),
        }
    }

    // One that only a look left behind is nothing that anybody misses.
    let gone = goes.iter().find(|(_, row)| !is_look(row));
    let gone = view.gone()?.max(gone.map(|(number, _)| *number));
    let done = store.write(|change| {
        let kept = |(number, _): &(u64, _)| change.row(*number).is_ok_and(|row| row.by_hand);
        if goes.iter().any(kept) {
            return Ok(false);
        }
        for (number, _) in &goes {
            change.remove(*number)?;
        }
        if let Some(gone) = gone {
            change.gone(gone)?;
        }
        Ok(true)
    })?;
    if !done {
        return Ok(false);
    }
    let unused = needs.unused();
    drop(view);
    clear(store, &unused, since(&rows))?;
    *store.next.lock().unwrap_or_else(PoisonError::into_inner) = Some(Next {
        limits,
        floor: always + floor,
        count: (rows.len() - goes.len()) as u64 + limits.wholes.min(limits.files) / 8,
        at_ms: now_ms + DAY_MS,
    });
    Ok(true)
}

/// The number that the next checkpoint has at least.
fn since(rows: &[(u64, Row)]) -> u64 {
    rows.first().map_or(0, |(number, _)| number + 1)
}

/// `since` is from when the pieces were looked for: a file that was saved after that can
/// need them again.
fn clear(store: &Store, unused: &[(Name, u64)], since: u64) -> Result<()> {
    let mut left = unused;
    while !left.is_empty() {
        let mut bytes = 0;
        let few = left.iter().take(PIECES_AT_ONCE).take_while(|(_, size)| {
            bytes += size;
            bytes <= BYTES_AT_ONCE
        });
        let (now, later) = left.split_at(few.count().max(1));
        let names: Vec<Name> = now.iter().map(|(name, _)| *name).collect();
        store.write(|change| change.clear(&names, since))?;
        left = later;
    }
    Ok(())
}

/// What some checkpoints need of all that is stored.
struct Needs<'a> {
    view: &'a View<'a>,
    sizes: &'a HashMap<Name, u64>,
    pieces: HashSet<Name>,
    /// With everything below them.
    listings: HashSet<Name>,
}

impl<'a> Needs<'a> {
    fn new(view: &'a View<'a>, sizes: &'a HashMap<Name, u64>) -> Self {
        Self {
            view,
            sizes,
            pieces: HashSet::new(),
            listings: HashSet::new(),
        }
    }

    /// Adds one, unless it takes more than `most` besides what is here already. The answer
    /// is how much it takes.
    fn add(&mut self, row: &Row, most: u64) -> Result<Option<u64>> {
        let (mut pieces, mut listings) = (HashSet::new(), HashSet::new());
        let size = |name: &Name| self.sizes.get(name).copied().unwrap_or(0);
        let mut piece = |name: &Name| match self.pieces.contains(name) || !pieces.insert(*name) {
            true => 0,
            false => size(name),
        };
        let mut bytes: u64 = row.pieces().map(&mut piece).sum();
        let mut left: Vec<Name> = row.whole.iter().map(|whole| whole.root).collect();
        while bytes <= most
            && let Some(name) = left.pop()
        {
            if self.listings.contains(&name) || !listings.insert(name) {
                continue;
            }
            bytes += size(&name);
            let listing = match self.view.listing(&name) {
                // Nobody gets at what is below it any more.
                Err(Error::Damaged) => continue,
                listing => listing?,
            };
            for (_, node) in listing.0 {
                match node {
                    Node::File(file) => bytes += file.pieces.iter().map(&mut piece).sum::<u64>(),
                    Node::Folder(folder) => left.push(folder.listing),
                    Node::Link(_) | Node::NotSaved(_) => {}
                }
            }
        }
        if bytes > most {
            return Ok(None);
        }
        self.pieces.extend(pieces);
        self.listings.extend(listings);
        Ok(Some(bytes))
    }

    fn unused(&self) -> Vec<(Name, u64)> {
        let needed = |name: &Name| self.pieces.contains(name) || self.listings.contains(name);
        let sizes = self.sizes.iter().filter(|(name, _)| !needed(name));
        sizes.map(|(name, size)| (*name, *size)).collect()
    }
}

#[cfg(test)]
mod tests {
    use akash_kernel::MemoryKernel;

    use super::*;

    const NOW: i64 = 1_760_000_000_000;

    struct Kept(MemoryKernel, Store);

    impl Kept {
        fn new() -> Self {
            let kernel = MemoryKernel::new(NOW).unwrap();
            let store = Store::open(&kernel, &"a".repeat(64), true).unwrap();
            Self(kernel, store.unwrap())
        }

        /// One file that takes 128 KiB.
        fn keep(&self, byte: u8) -> u64 {
            let kept = self.1.write(|change| {
                let file = change.file(&[byte; 100_000], false)?;
                let row = Row {
                    at_ms: NOW,
                    note: String::new(),
                    files: vec![("file".into(), Some(file))],
                    became: None,
                    by_hand: false,
                    whole: None,
                };
                change.checkpoint(&self.0, &row)
            });
            kept.unwrap()
        }
    }

    #[test]
    fn a_file_saved_after_the_look_keeps_what_it_needs() {
        let kept = Kept::new();
        let store = &kept.1;
        let first = kept.keep(1);
        store.write(|change| change.remove(first)).unwrap();
        let view = store.view().unwrap();
        let unused = Vec::from_iter(view.sizes().unwrap());
        let since = since(&view.rows().unwrap());
        drop(view);
        assert_eq!(unused.len(), 1);

        let second = kept.keep(1);
        clear(store, &unused, since).unwrap();
        let view = store.view().unwrap();
        let row = view.row(second).unwrap();
        for piece in row.pieces() {
            assert_eq!(view.piece(piece).unwrap(), [1; 100_000]);
        }
    }

    #[test]
    fn not_every_one_has_to_make_room() {
        let kept = Kept::new();
        let store = &kept.1;
        let limits = Limits {
            bytes: 1 << 20,
            ..Limits::default()
        };
        let is_too_much = || is_too_much(store, limits, NOW).unwrap();
        for n in 0..8 {
            kept.keep(n);
        }
        assert!(!is_too_much());
        kept.keep(8);
        assert!(is_too_much());
        make_room(store, limits, NOW).unwrap();
        assert_eq!(store.count().unwrap(), 7);
        let sizes = store.view().unwrap().sizes().unwrap();
        assert_eq!(store.used(), sizes.values().sum::<u64>());
        kept.keep(9);
        assert!(!is_too_much());
        kept.keep(10);
        assert!(is_too_much());
    }
}
