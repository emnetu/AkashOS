//! Who changed what, and the way back.
//!
//! A change and its entry are one write, so a power cut leaves both or neither. An undo
//! puts back exactly the bytes that were there before, and is a change with an entry too.
//!
//! Every change leads its thing to a new state, known by the number of the change. State 0
//! is what was there before the first one. An undo leads back to the state before. So a
//! change can be undone whenever its thing is in the state it led to. The bytes have to
//! match as well, because not every change has an entry: sample items move with the days,
//! and earlier versions of AkashOS kept no history.

mod sentence;
#[cfg(test)]
mod tests;

use std::{collections::BTreeSet, fmt, slice};

use akash_proto::{
    Actor, HISTORY_BYTES, HISTORY_DAYS, History, HistoryEntry, HistoryQuery, HistoryTarget,
    HistoryVersion, Item, ItemId, ItemKind, MemoryId, PastChange, Placement, RecordedSetting,
    Setting, Settings, Since, UndoOutcome,
};
use redb::{Key, ReadTransaction, ReadableTable, TableDefinition, Value};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use crate::{
    AkashFs, FsError, Result,
    store::{Change, ITEMS, RECORDS, SAMPLES, Store, broken},
};

/// By number: when it was, the room it takes, the address of its thing, and a [`Row`].
const ROWS: TableDefinition<u64, (i64, u64, &str, &[u8])> = TableDefinition::new("history");
/// What each change replaced. On its own, because it can be large and no list needs it.
const REPLACED: TableDefinition<u64, &[u8]> = TableDefinition::new("history replaced");
/// The changes to each thing, by its address, and the state each of them led to.
const STATES: TableDefinition<(&str, u64), u64> = TableDefinition::new("history states");
/// The next number, the room in use, and up to when changes had to leave early.
const TOTALS: TableDefinition<(), (u64, u64, Option<i64>)> = TableDefinition::new("history totals");

const CANVAS: &str = "canvas";
const MEMORIES: &str = "memories";
const MEMORY_ADDRESS: &str = "memory/";
const SETTINGS: (&str, &str) = ("settings", "person");

const KEPT_MS: i64 = HISTORY_DAYS * 24 * 60 * 60 * 1_000;
/// A pinned view holds everything it shows, and moving it changes a few bytes. From this
/// many unchanged bytes on, only the others are kept.
const WORTH_SHARING: usize = 1_000;

#[derive(Serialize, Deserialize)]
struct Row {
    #[serde(skip)]
    seq: u64,
    #[serde(skip)]
    at_ms: i64,
    by: Actor,
    target: HistoryTarget,
    sentence: String,
    name: Option<String>,
    from: u64,
    to: u64,
    /// The hash of what the change left behind. `None` if that was nothing.
    after: Option<String>,
    replaced: Replaced,
    /// For a sample item, whether it already was the person's.
    sample: Option<bool>,
    undoes: Option<u64>,
}

impl Row {
    /// Whether it led back to an earlier state. An undo of an undo leads forward again.
    fn goes_back(&self) -> bool {
        self.to < self.from
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Replaced {
    Nothing,
    Whole,
    /// All but this many bytes at the start and at the end, which stayed the same.
    Part {
        start: usize,
        end: usize,
    },
}

pub(crate) fn open_tables(change: &Change) -> Result<()> {
    change.table(ROWS)?;
    change.table(REPLACED)?;
    change.table(STATES)?;
    change.table(TOTALS)?;
    Ok(())
}

/// Changes things in someone's name. Everything done through this gets an entry in the
/// history and can be undone.
pub struct By<'a> {
    fs: &'a AkashFs,
    actor: Actor,
}

impl By<'_> {
    /// Like [`AkashFs::put`].
    pub fn put(&self, item: Item) -> Result<()> {
        self.put_all(vec![item])
    }

    /// Like [`AkashFs::put_all`], with an entry for each item.
    pub fn put_all(&self, items: Vec<Item>) -> Result<()> {
        self.fs.put_all_by(&self.actor, items)
    }

    /// Moves an item to the bin. `None` if there is no such item.
    pub fn remove(&self, id: &ItemId) -> Result<Option<PastChange>> {
        self.fs.remove_by(&self.actor, id)
    }

    /// Replaces any pin with the same id.
    pub fn pin(&self, placement: &Placement) -> Result<()> {
        let id = &placement.id;
        let bytes = serde_json::to_vec(placement)?;
        self.watch(&[HistoryTarget::Pin { id: id.clone() }], |change| {
            change.set_record(CANVAS, id, &bytes)
        })
    }

    pub fn unpin(&self, id: &str) -> Result<()> {
        self.watch(&[HistoryTarget::Pin { id: id.into() }], |change| {
            change.remove_record(CANVAS, id).map(drop)
        })
    }

    /// Saves all settings. Each recorded one that is different gets an entry of its own.
    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        let bytes = serde_json::to_vec(settings)?;
        let _changing = self.fs.change();
        self.fs
            .record_as(&self.actor, |recording| {
                let old = recorded(&recording.change.settings()?)?;
                let new = recorded(settings)?.into_iter();
                let changed: Vec<_> = new
                    .filter(|setting| !old.contains(setting))
                    .map(|(setting, _)| HistoryTarget::Setting { setting })
                    .collect();
                recording.watch(&changed, None, |change| {
                    change.set_record(SETTINGS.0, SETTINGS.1, &bytes)
                })
            })
            .map(drop)
    }

    /// Changes one setting. `continues` is the number of the change that this one goes on
    /// with, for as long as someone tries one value after the other: the two become one, or
    /// none once the setting is back where it started. `None` as well if nothing is different
    /// or the setting has no history.
    pub fn set(&self, to: Setting, continues: Option<u64>) -> Result<Option<PastChange>> {
        let _changing = self.fs.change();
        let last = self
            .fs
            .record_as(&self.actor, |recording| recording.set(to, continues))?;
        self.fs.past_change(last)
    }

    /// Takes one change back, unless something newer happened to the same thing. `None` if
    /// the change isn't in the history, or if nobody can tell any more what was there before.
    pub fn undo(&self, seq: u64) -> Result<Option<UndoOutcome>> {
        let fs = self.fs;
        let _changing = fs.change();
        let now_ms = fs.kernel.now_ms();
        let store = fs.store.read()?;
        let Some(row) = store.row(seq, now_ms)? else {
            return Ok(None);
        };
        // What came back and is undone again goes by the change that did it first.
        let row = match row.undoes.is_some() && !row.goes_back() {
            true => store.row(row.to, now_ms)?.unwrap_or(row),
            false => row,
        };
        if matches!(row.target, HistoryTarget::Memory { .. }) && self.actor != Actor::Person {
            return Ok(None);
        }
        let stored = store.stored(&row.target)?;
        let now = store.version(&row.target, stored.as_deref())?;
        let Some(replaced) = store.replaced(&row, stored, now_ms)? else {
            return Ok(None);
        };
        let before = store.version(&row.target, replaced.as_deref())?;
        if replaced.is_some() && before.is_none() {
            return Ok(None);
        }
        if !store.past(&row, now_ms)?.can_undo {
            return Ok(Some(UndoOutcome::ChangedSince { now, before }));
        }
        let undo = fs.record_as(&self.actor, |recording| {
            recording.put_back(&row, replaced.as_deref())
        })?;
        match (&row.target, &before) {
            (_, Some(HistoryVersion::Item { item })) => {
                let entries = fs.understand(vec![item.clone()]);
                fs.write().insert(entries);
            }
            (HistoryTarget::Item { id, .. }, _) => fs.write().remove(id),
            _ => {}
        }
        let Some(change) = fs.past_change(undo)? else {
            return Ok(None);
        };
        Ok(Some(UndoOutcome::Done {
            change,
            undone: fs.store.read()?.past(&row, now_ms)?,
            now: before,
        }))
    }

    fn watch(
        &self,
        targets: &[HistoryTarget],
        work: impl FnOnce(&Change) -> Result<()>,
    ) -> Result<()> {
        let _changing = self.fs.change();
        self.fs
            .record_as(&self.actor, |recording| {
                recording.watch(targets, None, work)
            })
            .map(drop)
    }
}

impl AkashFs {
    pub fn by(&self, actor: Actor) -> By<'_> {
        By { fs: self, actor }
    }

    pub fn settings(&self) -> Result<Settings> {
        self.store.read()?.settings()
    }

    /// Private, already sealed by the memory service. Never part of item search.
    pub fn sealed_memories(&self) -> Result<Vec<(MemoryId, Vec<u8>)>> {
        Ok(self
            .store
            .records(MEMORIES)?
            .into_iter()
            .map(|(id, bytes)| (MemoryId(id), bytes))
            .collect())
    }

    /// Only if this change still describes the current sealed value. Never
    /// returns a past version, even if it could be brought back.
    pub fn current_memory(&self, seq: u64) -> Result<Option<(MemoryId, Vec<u8>)>> {
        let Some(PastChange {
            target: HistoryTarget::Memory { id },
            can_undo: true,
            ..
        }) = self.past_change(Some(seq))?
        else {
            return Ok(None);
        };
        Ok(self.record(MEMORIES, &id.0)?.map(|bytes| (id, bytes)))
    }

    /// A key is still needed if its memory is here, or the history could bring
    /// it back. Look at both in one snapshot, including during a concurrent undo.
    pub fn retained_memory_ids(&self) -> Result<BTreeSet<MemoryId>> {
        let read = self.store.read()?;
        let mut ids = BTreeSet::new();
        let records = read.table(RECORDS)?;
        for entry in records.range((MEMORIES, "")..).map_err(broken)? {
            let (key, _) = entry.map_err(broken)?;
            let (space, id) = key.value();
            if space != MEMORIES {
                break;
            }
            ids.insert(MemoryId(id.into()));
        }
        let now = self.kernel.now_ms();
        let states = read.table(STATES)?;
        let rows = read.table(ROWS)?;
        for entry in states.range((MEMORY_ADDRESS, 0)..).map_err(broken)? {
            let (key, _) = entry.map_err(broken)?;
            let (address, seq) = key.value();
            let Some(id) = address.strip_prefix(MEMORY_ADDRESS) else {
                break;
            };
            if let Some(row) = rows.get(seq).map_err(broken)?
                && !is_over(row.value().0, now)
            {
                ids.insert(MemoryId(id.into()));
            }
        }
        Ok(ids)
    }

    /// Saves one transaction with an undo number per revision. Automatic saves
    /// belong to AkashOS, never to the person or to a proposing agent.
    pub fn save_memories(&self, by: Actor, revisions: &[(MemoryId, Vec<u8>)]) -> Result<Vec<u64>> {
        if !matches!(by, Actor::Person | Actor::AkashOs) {
            return Err(FsError::Store("invalid author for a memory".into()));
        }
        let _changing = self.change();
        let mut numbers = Vec::with_capacity(revisions.len());
        self.record_as(&by, |recording| {
            for (id, bytes) in revisions {
                let seq = recording.next;
                let target = HistoryTarget::Memory { id: id.clone() };
                recording.watch(&[target], None, |change| {
                    change.set_record(MEMORIES, &id.0, bytes)
                })?;
                if recording.next == seq {
                    return Err(FsError::Store("expected a new memory revision".into()));
                }
                numbers.push(seq);
            }
            Ok(())
        })?;
        Ok(numbers)
    }

    /// Also forget a memory that was undone. No undo, bin entry or new history row.
    /// May be repeated after a power cut while its key was being erased.
    pub fn forget_memories(&self, ids: &[MemoryId]) -> Result<()> {
        let _changing = self.change();
        self.store.write(|change| {
            let (next, mut used, left_early) = change.totals()?;
            let mut rows = change.0.open_table(ROWS).map_err(broken)?;
            let mut replaced = change.0.open_table(REPLACED).map_err(broken)?;
            let mut states = change.0.open_table(STATES).map_err(broken)?;
            for id in ids {
                change.remove_record(MEMORIES, &id.0)?;
                let address = address(&HistoryTarget::Memory { id: id.clone() });
                let range = (address.as_str(), 0)..=(address.as_str(), u64::MAX);
                let entries = states
                    .range(range)
                    .map_err(broken)?
                    .map(|row| Ok(row.map_err(broken)?.0.value().1))
                    .collect::<Result<Vec<_>>>()?;
                for seq in entries {
                    if let Some(row) = rows.remove(seq).map_err(broken)? {
                        used = used.saturating_sub(row.value().1);
                    }
                    replaced.remove(seq).map_err(broken)?;
                    states.remove((address.as_str(), seq)).map_err(broken)?;
                }
            }
            let mut totals = change.0.open_table(TOTALS).map_err(broken)?;
            totals
                .insert((), (next, used, left_early))
                .map_err(broken)?;
            Ok(())
        })
    }

    /// Everything pinned, by id. One damaged pin must not keep the others from the person.
    pub fn pins(&self) -> Result<Vec<Placement>> {
        let pins = self.store.records(CANVAS)?;
        let readable = |(id, bytes): &(String, Vec<u8>)| readable(format_args!("pin {id}"), bytes);
        Ok(pins.iter().filter_map(readable).collect())
    }

    /// What changed, the newest first. With `bin`, only what was deleted and is still gone.
    pub fn history(&self, query: &HistoryQuery) -> Result<History> {
        const USUAL: usize = 50;
        const MOST: usize = 200;
        let limit = match usize::from(query.limit) {
            0 => USUAL,
            limit => limit.min(MOST),
        };
        let now_ms = self.kernel.now_ms();
        let words = query.words.to_lowercase();
        let says = |row: &Row| {
            let sentence = row.sentence.to_lowercase();
            words.split_whitespace().all(|word| sentence.contains(word))
        };
        let store = self.store.read()?;
        let (_, _, left_early_ms) = store.totals()?;
        let mut history = History {
            complete_after_ms: left_early_ms.filter(|at_ms| !is_over(*at_ms, now_ms)),
            ..History::default()
        };
        for row in rows_before(&store, query.before.unwrap_or(u64::MAX), now_ms)? {
            let row = row?;
            let is_someone_else = query.by.is_some_and(|who| who != row.by.who());
            let is_told_elsewhere = query.without_undos && !query.bin && row.undoes.is_some();
            let is_item = matches!(row.target, HistoryTarget::Item { .. });
            let is_deletion = is_item && row.after.is_none();
            if is_someone_else || is_told_elsewhere || query.bin && !is_deletion || !says(&row) {
                continue;
            }
            let change = store.past(&row, now_ms)?;
            if query.bin && change.bin_until_ms.is_none() {
                continue;
            }
            if history.entries.len() == limit {
                history.next = Some(row.seq + 1);
                break;
            }
            history.entries.push(HistoryEntry::Change(change));
        }
        Ok(history)
    }

    /// The newest change of the person that can be undone, for "undo that". Its sentence says
    /// what it was: "Deleted Lease draft". Undos are passed over, so asking for this and undoing
    /// it again and again goes further and further back. What somebody else did is passed over
    /// too: the person may not have noticed it, and it has its own way back where it stands.
    pub fn newest_undoable(&self) -> Result<Option<PastChange>> {
        self.newest(|row| row.undoes.is_none(), |_| false)
    }

    /// The change that was undone last, for "bring that back". What it says of itself since
    /// then names the undo to undo. Doing that again and again brings back one change after
    /// the other. Once the change is forgotten, its undo stands for it.
    ///
    /// `None` as soon as the person did something new, as in every editor. Who asks for it
    /// then doesn't think of what they undid before, and it might delete something.
    pub fn newest_undone(&self) -> Result<Option<PastChange>> {
        let Some(undo) = self.newest(Row::goes_back, |row| row.undoes.is_none())? else {
            return Ok(None);
        };
        let undone = self.past_change(undo.undoes)?.filter(|undone| {
            matches!(undone.since, Some(Since::Undone { by: Some(by), .. }) if by == undo.seq)
        });
        Ok(undone.or(Some(undo)))
    }

    /// The person's newest that is meant and can be undone, unless one that `ends` it is newer.
    fn newest(
        &self,
        is_meant: impl Fn(&Row) -> bool,
        ends: impl Fn(&Row) -> bool,
    ) -> Result<Option<PastChange>> {
        let now_ms = self.kernel.now_ms();
        let store = self.store.read()?;
        for row in rows_before(&store, u64::MAX, now_ms)? {
            let row = row?;
            if row.by != Actor::Person {
                continue;
            }
            if ends(&row) {
                break;
            }
            if !is_meant(&row) {
                continue;
            }
            let change = store.past(&row, now_ms)?;
            if change.can_undo {
                return Ok(Some(change));
            }
        }
        Ok(None)
    }

    pub(crate) fn past_change(&self, seq: Option<u64>) -> Result<Option<PastChange>> {
        let Some(seq) = seq else {
            return Ok(None);
        };
        let now_ms = self.kernel.now_ms();
        let store = self.store.read()?;
        let row = store.row(seq, now_ms)?;
        row.map(|row| store.past(&row, now_ms)).transpose()
    }

    /// Does `work` as one change with its entries in the history, and returns the number of
    /// the last one. Whoever calls this holds the lock on changes.
    pub(crate) fn record_as(
        &self,
        actor: &Actor,
        work: impl FnOnce(&mut Recording) -> Result<()>,
    ) -> Result<Option<u64>> {
        record(
            &self.store,
            actor,
            self.kernel.now_ms(),
            HISTORY_BYTES,
            work,
        )
    }
}

/// If the history takes more than `room` bytes afterwards, its oldest changes leave.
fn record(
    store: &Store,
    by: &Actor,
    now_ms: i64,
    room: u64,
    work: impl FnOnce(&mut Recording) -> Result<()>,
) -> Result<Option<u64>> {
    store.write(|change| {
        let (next, used, left_early_ms) = change.totals()?;
        let mut recording = Recording {
            change,
            by,
            now_ms,
            first: next,
            next,
            used,
            left_early_ms,
        };
        work(&mut recording)?;
        let last = (recording.next > recording.first).then(|| recording.next - 1);
        if last.is_none() && recording.first == next {
            return Ok(None);
        }
        recording.make_room(room)?;
        // The number of a change that was taken out again isn't given to another one.
        let next = recording.next.max(next);
        let totals = (next, recording.used, recording.left_early_ms);
        let mut table = change.0.open_table(TOTALS).map_err(broken)?;
        table.insert((), totals).map_err(broken)?;
        Ok(last)
    })
}

/// A change in progress that writes down what it does.
pub(crate) struct Recording<'a> {
    change: &'a Change,
    by: &'a Actor,
    now_ms: i64,
    /// The number of the first entry this change writes.
    first: u64,
    next: u64,
    used: u64,
    left_early_ms: Option<i64>,
}

impl Recording<'_> {
    pub fn put_item(&mut self, item: &Item) -> Result<()> {
        let target = HistoryTarget::Item {
            id: item.id.clone(),
            kind: item.kind(),
        };
        self.watch(&[target], None, |change| {
            change.put_item(item)?;
            change.claim_sample(&item.id)
        })
    }

    pub fn remove_item(&mut self, id: &ItemId, kind: ItemKind) -> Result<()> {
        let id = id.clone();
        let target = HistoryTarget::Item {
            id: id.clone(),
            kind,
        };
        self.watch(&[target], None, |change| {
            change.remove_item(&id)?;
            change.claim_sample(&id)
        })
    }

    fn set(&mut self, to: Setting, continues: Option<u64>) -> Result<()> {
        let mut settings = self.change.settings()?;
        let recorded = to.name().recorded();
        settings.set(to);
        let bytes = serde_json::to_vec(&settings)?;
        let save = |change: &Change| change.set_record(SETTINGS.0, SETTINGS.1, &bytes);
        let Some(setting) = recorded else {
            return save(self.change);
        };
        let target = HistoryTarget::Setting { setting };
        let earlier = match continues {
            Some(seq) => self.take_out(seq, &target)?,
            None => None,
        };
        let old = match earlier {
            Some(old) => old,
            None => self.change.stored(&target)?,
        };
        save(self.change)?;
        self.add(target, old, None, None)
    }

    /// Takes the newest change out of the history, for one that goes on with it, and returns
    /// what was there before. `None` if this isn't the newest, or not one of the same kind.
    fn take_out(&mut self, seq: u64, target: &HistoryTarget) -> Result<Option<Option<Vec<u8>>>> {
        let newest = self.next - 1;
        let row = match seq == newest {
            true => self.change.row(seq, self.now_ms)?,
            false => None,
        };
        let stored = self.change.stored(target)?;
        let Some(row) = row.filter(|row| {
            row.target == *target
                && row.by == *self.by
                && row.undoes.is_none()
                && row.after == hash(stored.as_deref())
        }) else {
            return Ok(None);
        };
        let before = self.change.replaced(&row, stored, self.now_ms)?;
        if before.is_some() {
            self.forget(&[(seq, address(target))])?;
            (self.first, self.next) = (seq, seq);
        }
        Ok(before)
    }

    /// Makes a thing what it was before a change: `value`, to the byte.
    fn put_back(&mut self, undone: &Row, value: Option<&[u8]>) -> Result<()> {
        let target = &undone.target;
        self.watch(
            slice::from_ref(target),
            Some(undone),
            |change| match target {
                HistoryTarget::Item { id, .. } => {
                    let mut items = change.0.open_table(ITEMS).map_err(broken)?;
                    match value {
                        Some(bytes) => items.insert(id.as_str(), bytes).map_err(broken)?,
                        None => items.remove(id.as_str()).map_err(broken)?,
                    };
                    if let Some(theirs) = undone.sample {
                        let mut samples = change.0.open_table(SAMPLES).map_err(broken)?;
                        samples.insert(id.as_str(), theirs).map_err(broken)?;
                    }
                    Ok(())
                }
                HistoryTarget::Pin { id } => match value {
                    Some(bytes) => change.set_record(CANVAS, id, bytes),
                    None => change.remove_record(CANVAS, id).map(drop),
                },
                HistoryTarget::Memory { id } => match value {
                    Some(bytes) => change.set_record(MEMORIES, &id.0, bytes),
                    None => change.remove_record(MEMORIES, &id.0).map(drop),
                },
                HistoryTarget::Setting { setting } => {
                    let mut settings = change.settings()?;
                    set(&mut settings, *setting, value.unwrap_or_default())?;
                    let bytes = serde_json::to_vec(&settings)?;
                    change.set_record(SETTINGS.0, SETTINGS.1, &bytes)
                }
            },
        )
    }

    /// Does `work` and adds an entry for each of these things that is different afterwards.
    /// If that is an undo, `undone` is the change it takes back.
    fn watch(
        &mut self,
        targets: &[HistoryTarget],
        undone: Option<&Row>,
        work: impl FnOnce(&Change) -> Result<()>,
    ) -> Result<()> {
        let look = |target| Ok((self.change.stored(target)?, self.change.sample(target)?));
        let before = targets.iter().map(look).collect::<Result<Vec<_>>>()?;
        work(self.change)?;
        for (target, (old, sample)) in targets.iter().zip(before) {
            self.add(target.clone(), old, sample, undone)?;
        }
        Ok(())
    }

    fn add(
        &mut self,
        mut target: HistoryTarget,
        old: Option<Vec<u8>>,
        sample: Option<bool>,
        undone: Option<&Row>,
    ) -> Result<()> {
        let new = self.change.stored(&target)?;
        if new == old {
            return Ok(());
        }
        let was = self.change.version(&target, old.as_deref())?;
        let is = self.change.version(&target, new.as_deref())?;
        // What can't be read wasn't there for anyone, and an undo doesn't bring it back.
        let old = old.filter(|_| was.is_some());
        let seq = self.next;
        let address = address(&target);
        let (_, from) = self.change.last(&address)?;
        let to = undone.map_or(seq, |undone| undone.from);
        let told = sentence::tell(&target, was.as_ref(), is.as_ref(), to < from);
        let Some((sentence, name)) = told else {
            return Ok(());
        };
        if let (HistoryTarget::Item { kind, .. }, Some(HistoryVersion::Item { item })) =
            (&mut target, is.or(was))
        {
            *kind = item.kind();
        }

        let (replaced, kept) = difference(old.as_deref(), new.as_deref());
        let row = serde_json::to_vec(&Row {
            seq,
            at_ms: self.now_ms,
            by: self.by.clone(),
            target,
            sentence,
            name,
            from,
            to,
            after: hash(new.as_deref()),
            replaced,
            sample,
            undoes: undone.map(|undone| undone.seq),
        })?;
        let room = (row.len() + kept.len() + address.len()) as u64;

        let tables = &self.change.0;
        let mut rows = tables.open_table(ROWS).map_err(broken)?;
        rows.insert(seq, (self.now_ms, room, address.as_str(), row.as_slice()))
            .map_err(broken)?;
        if !kept.is_empty() {
            let mut replaced = tables.open_table(REPLACED).map_err(broken)?;
            replaced.insert(seq, kept).map_err(broken)?;
        }
        let mut states = tables.open_table(STATES).map_err(broken)?;
        states.insert((address.as_str(), seq), to).map_err(broken)?;
        self.next += 1;
        self.used += room;
        Ok(())
    }

    /// Lets the oldest changes go: those that are too old, and others for as long as there
    /// is too little room. What is in the bin has no other copy, so it goes last. What was
    /// only just recorded stays.
    fn make_room(&mut self, room: u64) -> Result<()> {
        let rows = self.change.0.open_table(ROWS).map_err(broken)?;
        let mut used = self.used;
        let mut leaving = Vec::new();
        let mut last = Vec::new();
        for entry in rows.range(..self.first).map_err(broken)? {
            let (seq, row) = entry.map_err(broken)?;
            let (at_ms, size, address, _) = row.value();
            if !is_over(at_ms, self.now_ms) {
                if used <= room {
                    // The clock may have been ahead for a while. Look behind that.
                    if at_ms > self.now_ms {
                        continue;
                    }
                    break;
                }
                let row = parse(seq.value(), row.value(), self.now_ms);
                if row.map_or(Ok(false), |row| self.change.is_in_bin(&row))? {
                    last.push((seq.value(), address.to_owned(), at_ms, size));
                    continue;
                }
                self.left_early_ms = self.left_early_ms.max(Some(at_ms.min(self.now_ms)));
            }
            used = used.saturating_sub(size);
            leaving.push((seq.value(), address.to_owned()));
        }
        drop(rows);
        for (seq, address, at_ms, size) in last {
            if used <= room {
                break;
            }
            self.left_early_ms = self.left_early_ms.max(Some(at_ms.min(self.now_ms)));
            used = used.saturating_sub(size);
            leaving.push((seq, address));
        }
        self.forget(&leaving)
    }

    /// Takes changes out of the history, by number and address. What they did stays.
    fn forget(&mut self, leaving: &[(u64, String)]) -> Result<()> {
        let tables = &self.change.0;
        let mut rows = tables.open_table(ROWS).map_err(broken)?;
        let mut replaced = tables.open_table(REPLACED).map_err(broken)?;
        let mut states = tables.open_table(STATES).map_err(broken)?;
        for (seq, address) in leaving {
            if let Some(row) = rows.remove(seq).map_err(broken)? {
                self.used = self.used.saturating_sub(row.value().1);
            }
            replaced.remove(seq).map_err(broken)?;
            states.remove((address.as_str(), *seq)).map_err(broken)?;
        }
        Ok(())
    }
}

/// What can be read from the store and from a change in progress alike.
trait Reads {
    fn table<K: Key + 'static, V: Value + 'static>(
        &self,
        table: TableDefinition<K, V>,
    ) -> Result<impl ReadableTable<K, V>>;

    fn totals(&self) -> Result<(u64, u64, Option<i64>)> {
        let totals = self.table(TOTALS)?;
        let totals = totals.get(()).map_err(broken)?;
        Ok(totals.map_or((1, 0, None), |totals| totals.value()))
    }

    fn settings(&self) -> Result<Settings> {
        let records = self.table(RECORDS)?;
        let settings = records.get(SETTINGS).map_err(broken)?;
        let settings = settings.and_then(|bytes| readable("the settings", bytes.value()));
        Ok(settings.unwrap_or_default())
    }

    /// The bytes that stand for a thing now.
    fn stored(&self, target: &HistoryTarget) -> Result<Option<Vec<u8>>> {
        match target {
            HistoryTarget::Item { id, .. } => {
                let items = self.table(ITEMS)?;
                let item = items.get(id.as_str()).map_err(broken)?;
                Ok(item.map(|bytes| bytes.value().to_vec()))
            }
            HistoryTarget::Pin { id } => {
                let records = self.table(RECORDS)?;
                let pin = records.get((CANVAS, id.as_str())).map_err(broken)?;
                Ok(pin.map(|bytes| bytes.value().to_vec()))
            }
            HistoryTarget::Memory { id } => {
                let records = self.table(RECORDS)?;
                let memory = records.get((MEMORIES, id.0.as_str())).map_err(broken)?;
                Ok(memory.map(|bytes| bytes.value().to_vec()))
            }
            HistoryTarget::Setting { setting } => {
                let mut settings = recorded(&self.settings()?)?.into_iter();
                let stored = settings.find(|(recorded, _)| recorded == setting);
                Ok(stored.map(|(_, value)| value))
            }
        }
    }

    /// Such bytes as something to show. `None` also if they can't be read.
    fn version(
        &self,
        target: &HistoryTarget,
        stored: Option<&[u8]>,
    ) -> Result<Option<HistoryVersion>> {
        let Some(stored) = stored else {
            return Ok(None);
        };
        Ok(match target {
            HistoryTarget::Item { id, .. } => {
                readable(format_args!("item {id}"), stored).map(|item: Item| HistoryVersion::Item {
                    item: Item {
                        id: id.clone(),
                        ..item
                    },
                })
            }
            HistoryTarget::Pin { id } => readable(format_args!("pin {id}"), stored)
                .map(|placement| HistoryVersion::Pin { placement }),
            HistoryTarget::Memory { id } => Some(HistoryVersion::Memory { id: id.clone() }),
            HistoryTarget::Setting { setting } => {
                let mut settings = self.settings()?;
                let is_set = set(&mut settings, *setting, stored).is_ok();
                is_set.then_some(HistoryVersion::Settings { settings })
            }
        })
    }

    /// For a sample item, whether it is the person's by now.
    fn sample(&self, target: &HistoryTarget) -> Result<Option<bool>> {
        let HistoryTarget::Item { id, .. } = target else {
            return Ok(None);
        };
        let samples = self.table(SAMPLES)?;
        let theirs = samples.get(id.as_str()).map_err(broken)?;
        Ok(theirs.map(|theirs| theirs.value()))
    }

    /// The number of the last change to a thing, and the state it is in.
    fn last(&self, address: &str) -> Result<(u64, u64)> {
        let states = self.table(STATES)?;
        let mut changes = states
            .range((address, 0)..=(address, u64::MAX))
            .map_err(broken)?;
        let last = changes.next_back().transpose().map_err(broken)?;
        Ok(last.map_or((0, 0), |(change, state)| (change.value().1, state.value())))
    }

    /// One change, unless it is too old or damaged.
    fn row(&self, seq: u64, now_ms: i64) -> Result<Option<Row>> {
        let rows = self.table(ROWS)?;
        let row = rows.get(seq).map_err(broken)?;
        Ok(row.and_then(|row| parse(seq, row.value(), now_ms)))
    }

    /// The bytes a change replaced, worked out from the ones its thing has `now`. The inner
    /// `None` says that nothing was there, the outer one that it can't be told any more.
    fn replaced(
        &self,
        row: &Row,
        now: Option<Vec<u8>>,
        now_ms: i64,
    ) -> Result<Option<Option<Vec<u8>>>> {
        let address = address(&row.target);
        // The part that is kept only fits what the change left behind. If that is no longer
        // there, the way to it leads back through every change since. If one of those is
        // missing or something changed without an entry, the bytes don't match on the way.
        let is_there = hash(now.as_deref()) == row.after;
        let last = if is_there { row.seq } else { u64::MAX };
        let states = self.table(STATES)?;
        let since = (address.as_str(), row.seq)..=(address.as_str(), last);
        let mut value = Some(now);
        for change in states.range(since).map_err(broken)?.rev() {
            let (_, seq) = change.map_err(broken)?.0.value();
            let Some(row) = self.row(seq, now_ms)? else {
                continue;
            };
            let kept = self.table(REPLACED)?;
            let kept = kept.get(seq).map_err(broken)?;
            let kept = kept.as_ref().map_or(&[][..], |kept| kept.value());
            value = match row.replaced {
                Replaced::Nothing => Some(None),
                Replaced::Whole => Some(Some(kept.to_vec())),
                Replaced::Part { start, end } => value
                    .filter(|value| hash(value.as_deref()) == row.after)
                    .flatten()
                    .and_then(|value| joined(&value, start, kept, end))
                    .map(Some),
            };
        }
        Ok(value)
    }

    /// The change that led a thing away from where `row` had led it, for the last time.
    /// `None` if there is no entry for that, or not any more.
    fn led_away(&self, row: &Row, now_ms: i64) -> Result<Option<Row>> {
        let address = address(&row.target);
        let states = self.table(STATES)?;
        let since = (address.as_str(), row.seq)..=(address.as_str(), u64::MAX);
        let mut newer = None;
        for change in states.range(since).map_err(broken)?.rev() {
            let (change, state) = change.map_err(broken)?;
            if state.value() == row.to {
                break;
            }
            newer = Some(change.value().1);
        }
        newer.map_or(Ok(None), |seq| self.row(seq, now_ms))
    }

    /// Whether a change deleted its thing, and nothing has happened to that since.
    fn is_in_bin(&self, row: &Row) -> Result<bool> {
        Ok(row.after.is_none()
            && self.last(&address(&row.target))?.0 == row.seq
            && self.stored(&row.target)?.is_none())
    }

    /// A change as it is shown. Undoing goes by this as well.
    fn past(&self, row: &Row, now_ms: i64) -> Result<PastChange> {
        let (_, state) = self.last(&address(&row.target))?;
        let stored = hash(self.stored(&row.target)?.as_deref());
        let is_as_left_by = |row: &Row| state == row.to && stored == row.after;
        let can_undo = is_as_left_by(row);
        let since = match can_undo {
            true => None,
            false => Some(match self.led_away(row, now_ms)? {
                // Only an undo leads back to where a thing was before.
                Some(undo) if undo.to == row.from => Since::Undone {
                    at_ms: undo.at_ms,
                    by: is_as_left_by(&undo).then_some(undo.seq),
                },
                newer => Since::Changed {
                    removed: newer
                        .as_ref()
                        .map_or(&stored, |newer| &newer.after)
                        .is_none(),
                    at_ms: newer.map(|newer| newer.at_ms),
                },
            }),
        };
        Ok(PastChange {
            seq: row.seq,
            at_ms: row.at_ms,
            by: row.by.clone(),
            sentence: row.sentence.clone(),
            name: row.name.clone(),
            target: row.target.clone(),
            can_undo,
            since,
            removed: row.after.is_none(),
            undoes: row.undoes,
            bin_until_ms: self.is_in_bin(row)?.then_some(row.at_ms + KEPT_MS),
        })
    }
}

impl Reads for ReadTransaction {
    fn table<K: Key + 'static, V: Value + 'static>(
        &self,
        table: TableDefinition<K, V>,
    ) -> Result<impl ReadableTable<K, V>> {
        self.open_table(table).map_err(broken)
    }
}

impl Reads for Change {
    fn table<K: Key + 'static, V: Value + 'static>(
        &self,
        table: TableDefinition<K, V>,
    ) -> Result<impl ReadableTable<K, V>> {
        self.0.open_table(table).map_err(broken)
    }
}

/// The changes before a number, the newest first.
fn rows_before(
    store: &ReadTransaction,
    seq: u64,
    now_ms: i64,
) -> Result<impl Iterator<Item = Result<Row>> + use<>> {
    let rows = store.open_table(ROWS).map_err(broken)?;
    let rows = rows.range_owned(..seq).map_err(broken)?;
    Ok(rows.rev().filter_map(move |entry| match entry {
        Ok((seq, row)) => parse(seq.value(), row.value(), now_ms).map(Ok),
        Err(error) => Some(Err(broken(error))),
    }))
}

fn parse(seq: u64, stored: (i64, u64, &str, &[u8]), now_ms: i64) -> Option<Row> {
    let (at_ms, _, _, row) = stored;
    if is_over(at_ms, now_ms) {
        return None;
    }
    let row: Row = readable(format_args!("change {seq}"), row)?;
    Some(Row { seq, at_ms, ..row })
}

fn is_over(at_ms: i64, now_ms: i64) -> bool {
    at_ms + KEPT_MS <= now_ms
}

fn readable<T: DeserializeOwned>(what: impl fmt::Display, stored: &[u8]) -> Option<T> {
    serde_json::from_slice(stored)
        .map_err(FsError::from)
        .inspect_err(|error| tracing::error!(%what, %error, "left out what can't be read"))
        .ok()
}

/// What the changes to a thing are found by. Without the kind of an item: that can change.
fn address(target: &HistoryTarget) -> String {
    match target {
        HistoryTarget::Item { id, .. } => format!("item/{id}"),
        HistoryTarget::Pin { id } => format!("pin/{id}"),
        HistoryTarget::Memory { id } => format!("{MEMORY_ADDRESS}{}", id.0),
        HistoryTarget::Setting { setting } => {
            let setting = match setting {
                RecordedSetting::Name => "name",
                RecordedSetting::Appearance => "appearance",
                RecordedSetting::Theme => "theme",
                RecordedSetting::Motion => "motion",
                RecordedSetting::TextSize => "text_size",
                RecordedSetting::CodeSize => "code_size",
                RecordedSetting::WrapLines => "wrap_lines",
            };
            format!("setting/{setting}")
        }
    }
}

/// The settings with a history, and their values. All others are named here too, so that
/// whoever adds a setting decides whether it gets one.
fn recorded(settings: &Settings) -> serde_json::Result<[(RecordedSetting, Vec<u8>); 7]> {
    let Settings {
        name,
        appearance,
        theme,
        motion,
        text_size,
        code_size,
        wrap_lines,
        onboarded: _,
        provider: _,
        chatgpt_plan_seen: _,
    } = settings;
    Ok([
        (RecordedSetting::Name, serde_json::to_vec(name)?),
        (RecordedSetting::Appearance, serde_json::to_vec(appearance)?),
        (RecordedSetting::Theme, serde_json::to_vec(theme)?),
        (RecordedSetting::Motion, serde_json::to_vec(motion)?),
        (RecordedSetting::TextSize, serde_json::to_vec(text_size)?),
        (RecordedSetting::CodeSize, serde_json::to_vec(code_size)?),
        (RecordedSetting::WrapLines, serde_json::to_vec(wrap_lines)?),
    ])
}

fn set(settings: &mut Settings, setting: RecordedSetting, value: &[u8]) -> serde_json::Result<()> {
    match setting {
        RecordedSetting::Name => settings.name = serde_json::from_slice(value)?,
        RecordedSetting::Appearance => settings.appearance = serde_json::from_slice(value)?,
        RecordedSetting::Theme => settings.theme = serde_json::from_slice(value)?,
        RecordedSetting::Motion => settings.motion = serde_json::from_slice(value)?,
        RecordedSetting::TextSize => settings.text_size = serde_json::from_slice(value)?,
        RecordedSetting::CodeSize => settings.code_size = serde_json::from_slice(value)?,
        RecordedSetting::WrapLines => settings.wrap_lines = serde_json::from_slice(value)?,
    }
    Ok(())
}

fn hash(stored: Option<&[u8]>) -> Option<String> {
    stored.map(|bytes| format!("{:x}", Sha256::digest(bytes)))
}

/// What to keep of `old`, so that it can be had again from `new`.
fn difference<'a>(old: Option<&'a [u8]>, new: Option<&[u8]>) -> (Replaced, &'a [u8]) {
    let Some(old) = old else {
        return (Replaced::Nothing, &[]);
    };
    let new = new.unwrap_or_default();
    let is_same = |(a, b): &(&u8, &u8)| a == b;
    let start = old.iter().zip(new).take_while(is_same).count();
    let (old_rest, new_rest) = (old[start..].iter().rev(), new[start..].iter().rev());
    let end = old_rest.zip(new_rest).take_while(is_same).count();
    if start + end < WORTH_SHARING {
        return (Replaced::Whole, old);
    }
    (Replaced::Part { start, end }, &old[start..old.len() - end])
}

/// Turns [`difference`] around.
fn joined(new: &[u8], start: usize, kept: &[u8], end: usize) -> Option<Vec<u8>> {
    let tail = new.len().checked_sub(end)?;
    Some([new.get(..start)?, kept, &new[tail..]].concat())
}
