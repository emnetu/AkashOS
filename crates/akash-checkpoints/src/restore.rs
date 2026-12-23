//! The way back to a whole project as it was.
//!
//! What is there now is saved first. What that checkpoint doesn't hold is never changed or
//! removed, because nobody could undo that.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
    ffi::OsStr,
    io::{self, ErrorKind},
};

use akash_kernel::{Fingerprint, RecoveryBatch, RecoveryFolder};
use akash_proto::{CheckpointId, RestoreSkipped, RestoreSkippedWhy, Restored};

use crate::{
    Error, Result,
    plan::{Area, Plan, Step, respelled, same},
    progress::{Amount, Meter},
    seal::Name,
    store::PIECE,
    tree::{self, Folder, Kept, Listing, MOST_NAMED, Node, Raw},
};

/// One place, or all of them.
pub(crate) struct Sides<T> {
    /// As it was when the person was asked.
    pub seen: T,
    /// As it was saved right before this, which is the way to undo it.
    pub now: T,
    /// As it was back then.
    pub then: T,
}

/// Turns `now` into `then`, except for what isn't as it was `seen`.
pub(crate) fn restore(
    plan: &Plan,
    root: &RecoveryFolder,
    undo: CheckpointId,
    roots: &Sides<Name>,
    meter: &Meter,
) -> Result<Restored> {
    let mut work = Work {
        plan,
        meter,
        path: Vec::new(),
        buffer: vec![0; PIECE],
        respelled: HashMap::new(),
        batch: root.batch(),
        changes: 0,
        files: 0,
        skipped: BTreeMap::new(),
    };
    let sides = Sides {
        seen: plan.view.listing(&roots.seen)?,
        now: plan.view.listing(&roots.now)?,
        then: plan.view.listing(&roots.then)?,
    };
    // Nothing goes away before everything is back. So when there isn't enough room for it,
    // nothing is missing.
    work.bring_back(root, Area::Files, &sides)?;
    work.settle()?;
    work.certain()?;
    work.clear_away(root, Area::Files, &sides)?;
    work.certain()?;

    let skipped_count = work.skipped.len() as u64;
    let skipped = work.skipped.into_iter().take(MOST_NAMED);
    Ok(Restored {
        undo,
        files: work.files,
        skipped: skipped
            .map(|(path, why)| RestoreSkipped { path, why })
            .collect(),
        skipped_count,
    })
}

type Done<T> = std::result::Result<T, Stop>;

enum Stop {
    /// This stays as it is, and the rest goes on.
    Skip(RestoreSkippedWhy),
    /// Nothing else can be done either.
    Fail(Error),
}

const CHANGED: Stop = Stop::Skip(RestoreSkippedWhy::Changed);
const IN_THE_WAY: Stop = Stop::Skip(RestoreSkippedWhy::InTheWay);
/// A name that this system can't have.
const NO_NAME: Stop = Stop::Skip(RestoreSkippedWhy::Failed);

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        match error {
            Error::Damaged => Self::Skip(RestoreSkippedWhy::Damaged),
            error => Self::Fail(error),
        }
    }
}

/// From the project's folder.
impl From<io::Error> for Stop {
    fn from(error: io::Error) -> Self {
        use ErrorKind::{
            AlreadyExists, DirectoryNotEmpty, IsADirectory, NotADirectory, NotFound, QuotaExceeded,
            StorageFull,
        };
        match error.kind() {
            StorageFull | QuotaExceeded => Self::Fail(Error::NoRoom),
            AlreadyExists | DirectoryNotEmpty | IsADirectory | NotADirectory | NotFound => CHANGED,
            _ => Self::Skip(RestoreSkippedWhy::Failed),
        }
    }
}

struct Work<'a> {
    plan: &'a Plan<'a>,
    meter: &'a Meter,
    path: Vec<Raw>,
    buffer: Vec<u8>,
    /// Where only the spelling of a name was different, and the name it has now. `None` when
    /// that didn't work. What is there has to stay, because it is what should be back.
    respelled: HashMap<Vec<Raw>, Option<Raw>>,
    /// Files that are written, but don't have their names yet, and their paths.
    batch: RecoveryBatch<'a, Vec<Raw>>,
    /// All of them, also those of folders.
    changes: u64,
    files: u64,
    skipped: BTreeMap<String, RestoreSkippedWhy>,
}

impl<'a> Work<'a> {
    /// Brings back what is missing and what was different.
    fn bring_back(
        &mut self,
        folder: &RecoveryFolder<'a>,
        area: Area,
        sides: &Sides<Listing>,
    ) -> Result<()> {
        let changes = self.changes;
        let spelled = respelled(folder, &sides.now, &sides.then);
        let mut entries: Vec<_> = sides.then.0.iter().collect();
        // Git must never point to something that isn't back yet.
        entries.sort_by_key(|(name, _)| Reverse(tree::turn(&name.0)));
        for (name, then) in entries {
            let old = spelled.get(name);
            let place = Sides {
                seen: sides.seen.get(&old.unwrap_or(name).0),
                now: sides.now.get(&old.unwrap_or(name).0),
                then: Some(then),
            };
            self.path.push(name.clone());
            let done = self.put_back(folder, area, name, old, &place);
            self.note(done)?;
            self.path.pop();
        }
        self.flush(folder, changes)
    }

    fn put_back(
        &mut self,
        folder: &RecoveryFolder<'a>,
        area: Area,
        name: &Raw,
        old: Option<&Raw>,
        place: &Sides<Option<&Node>>,
    ) -> Done<()> {
        if let Some(old) = old {
            self.respell(folder, name, old, place)?;
        }
        let step = self.plan.step(area, name, place.now, place.then)?;
        if matches!(step, Step::Nothing | Step::GoAway(_)) {
            return Ok(());
        }
        let seen = self.seen(area, name, place.seen, place.now)?;
        let os = name.os().ok_or(NO_NAME)?;
        match step {
            Step::Into(now, then) => {
                let inner = folder.folder(os)?;
                let sides = self.sides(seen, Some(now), Some(then))?;
                self.opened(&inner, |work| {
                    work.bring_back(&inner, area.inside(name), &sides)
                })?;
                if now.changes_mode(then) {
                    let shown = matches!(seen, Some(Node::Folder(seen)) if seen.mode == now.mode);
                    if !shown || inner.mode()? != now.mode {
                        return Err(CHANGED);
                    }
                    self.close(&inner, then.mode)?;
                    self.changes += 1;
                }
                Ok(())
            }
            Step::Blocked => Err(IN_THE_WAY),
            _ if !same(seen, place.now) => Err(CHANGED),
            Step::ComeBack(then) => self.create(folder, area, name, None, then),
            Step::ChangeBack(now, then) => {
                let print = self.unchanged(folder, name, now)?;
                self.create(folder, area, name, Some(print), then)
            }
            Step::Swap(now, then) => {
                if !self.remove(folder, area, name, seen, now)? {
                    return Err(CHANGED);
                }
                self.create(folder, area, name, None, then)?;
                // Neither of the two is there until this.
                self.settle()?;
                Ok(())
            }
            Step::Nothing | Step::GoAway(_) => Ok(()),
        }
    }

    fn create(
        &mut self,
        folder: &RecoveryFolder<'a>,
        area: Area,
        name: &Raw,
        expected: Option<Fingerprint>,
        then: &Node,
    ) -> Done<()> {
        let os = name.os().ok_or(NO_NAME)?;
        match then {
            Node::Folder(then) => {
                let sides = self.sides(None, None, Some(then))?;
                let inner = folder.make_folder(os)?;
                self.changes += 1;
                inner.set_mode(then.mode | 0o700)?;
                self.bring_back(&inner, area.inside(name), &sides)?;
                self.close(&inner, then.mode)?;
            }
            Node::File(kept) => self.write(folder, os, expected, kept)?,
            Node::Link(to) => {
                folder.put_link(os, expected.as_ref(), to.os().ok_or(NO_NAME)?)?;
                self.changes += 1;
                self.did();
            }
            Node::NotSaved(_) => {}
        }
        Ok(())
    }

    /// Removes what wasn't there. Returns whether nothing of `now` is left.
    fn clear_away(
        &mut self,
        folder: &RecoveryFolder<'a>,
        area: Area,
        sides: &Sides<Listing>,
    ) -> Result<bool> {
        let changes = self.changes;
        let mut entries: Vec<_> = sides.now.0.iter().collect();
        // Git must never point to something that is gone already.
        entries.sort_by_key(|(name, _)| tree::turn(&name.0));
        let mut all = true;
        for (old, now) in entries {
            self.path.push(old.clone());
            let name = match self.respelled.get(&self.path).cloned() {
                None => old.clone(),
                Some(Some(name)) => {
                    self.path.pop();
                    self.path.push(name.clone());
                    name
                }
                Some(None) => {
                    self.path.pop();
                    all = false;
                    continue;
                }
            };
            let (seen, then) = (sides.seen.get(&old.0), sides.then.get(&name.0));
            let gone = self.take_away(folder, area, &name, seen, now, then);
            all &= self.note(gone)?.unwrap_or(false);
            self.path.pop();
        }
        self.flush(folder, changes)?;
        Ok(all)
    }

    /// Returns whether it is gone.
    fn take_away(
        &mut self,
        folder: &RecoveryFolder<'a>,
        area: Area,
        name: &Raw,
        seen: Option<&Node>,
        now: &Node,
        then: Option<&Node>,
    ) -> Done<bool> {
        match self.plan.step(area, name, Some(now), then)? {
            Step::GoAway(now) => {
                let seen = self.seen(area, name, seen, Some(now))?;
                self.remove(folder, area, name, seen, now)
            }
            Step::Into(inner_now, inner_then) => {
                let seen = self.seen(area, name, seen, Some(now))?;
                let sides = self.sides(seen, Some(inner_now), Some(inner_then))?;
                let inner = folder.folder(name.os().ok_or(NO_NAME)?)?;
                self.opened(&inner, |work| {
                    work.clear_away(&inner, area.inside(name), &sides)
                })?;
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    /// Returns whether it is gone. A folder stays when something in it does.
    fn remove(
        &mut self,
        folder: &RecoveryFolder<'a>,
        area: Area,
        name: &Raw,
        seen: Option<&Node>,
        now: &Node,
    ) -> Done<bool> {
        let os = name.os().ok_or(NO_NAME)?;
        let Node::Folder(now) = now else {
            if !same(seen, Some(now)) {
                return Err(CHANGED);
            }
            let print = self.unchanged(folder, name, now)?;
            folder.remove(os, &print)?;
            self.changes += 1;
            self.did();
            return Ok(true);
        };
        if !seen.is_some_and(Node::is_folder) {
            return Err(CHANGED);
        }
        let sides = self.sides(seen, Some(now), None)?;
        let inner = folder.folder(os)?;
        let all = self.opened(&inner, |work| {
            work.clear_away(&inner, area.leaving(name), &sides)
        })?;
        // Windows doesn't remove a folder while it is open.
        drop(inner);
        if all {
            folder.remove_folder(os)?;
            self.changes += 1;
        }
        Ok(all)
    }

    /// Gives something back the spelling of its name.
    fn respell(
        &mut self,
        folder: &RecoveryFolder<'a>,
        name: &Raw,
        old: &Raw,
        place: &Sides<Option<&Node>>,
    ) -> Done<()> {
        let mut path = self.path.clone();
        path.pop();
        path.push(old.clone());
        self.respelled.insert(path.clone(), None);
        if !same(place.seen, place.now) {
            return Err(CHANGED);
        }
        let names = (old.os().ok_or(NO_NAME)?, name.os().ok_or(NO_NAME)?);
        folder.respell(names.0, names.1)?;
        self.respelled.insert(path, Some(name.clone()));
        self.changes += 1;
        if same(place.now, place.then) && !place.now.is_some_and(Node::is_folder) {
            self.did();
        }
        Ok(())
    }

    /// One more file is as it was.
    fn did(&mut self) {
        self.files += 1;
        self.meter.add(Amount { files: 1, bytes: 0 });
    }

    fn write(
        &mut self,
        folder: &RecoveryFolder<'a>,
        name: &OsStr,
        expected: Option<Fingerprint>,
        kept: &Kept,
    ) -> Done<()> {
        let (plan, meter) = (self.plan, self.meter);
        let mut broken = None;
        let mut fill = |out: &mut dyn io::Write| {
            for piece in &kept.pieces {
                let bytes = plan.view.piece(piece).map_err(|e| {
                    broken = Some(e);
                    ErrorKind::Other
                })?;
                out.write_all(&bytes)?;
                meter.add(Amount {
                    files: 0,
                    bytes: bytes.len() as u64,
                });
            }
            Ok(())
        };
        loop {
            let (path, expected) = (self.path.clone(), expected.clone());
            let put = self
                .batch
                .put(path, folder, name, expected, kept.mode, &mut fill);
            match put.map_err(Stop::from) {
                Ok(()) => break,
                // What waits takes room, and so does what it replaces.
                Err(Stop::Fail(Error::NoRoom)) if self.settle()? > 0 => {}
                Err(stop) => return Err(broken.map_or(stop, Stop::from)),
            }
        }
        self.changes += 1;
        if self.batch.is_full() {
            self.settle()?;
        }
        Ok(())
    }

    /// Gives the files that wait their names. Returns how many there were.
    fn settle(&mut self) -> Result<usize> {
        let settled = self.batch.settle();
        let count = settled.len();
        for (path, placed) in settled {
            match placed {
                Ok(()) => self.did(),
                Err(e) => self.skip(tree::shown(&path), e.into())?,
            }
        }
        Ok(count)
    }

    /// Everything so far has to survive a power cut before anything else happens.
    fn certain(&self) -> Result<()> {
        self.batch.flush().map_err(|_| Error::NoFolder)
    }

    /// Makes sure that this is what was saved, and that it can be read back from there.
    fn unchanged(
        &mut self,
        folder: &RecoveryFolder<'a>,
        name: &Raw,
        now: &Node,
    ) -> Done<Fingerprint> {
        let name = name.os().ok_or(NO_NAME)?;
        match now {
            Node::File(kept) => {
                let mut file = folder.open(name)?;
                if file.names() > 1 && self.settle()? > 0 {
                    // Another name of it was replaced, and to Linux that is a change to it.
                    file = folder.open(name)?;
                }
                if file.size() != kept.bytes || file.mode() != kept.mode {
                    return Err(CHANGED);
                }
                for piece in &kept.pieces {
                    let saved = match self.plan.view.piece(piece) {
                        Err(Error::Damaged) => return Err(IN_THE_WAY),
                        saved => saved?,
                    };
                    let read = tree::fill(&mut file, &mut self.buffer)?;
                    if self.buffer[..read] != saved {
                        return Err(CHANGED);
                    }
                }
                file.settled()?.ok_or(CHANGED)
            }
            Node::Link(to) => {
                let (there, print) = folder.link(name)?;
                let same = Raw::new(&there).as_ref() == Some(to);
                same.then_some(print).ok_or(CHANGED)
            }
            Node::Folder(_) | Node::NotSaved(_) => Err(CHANGED),
        }
    }

    /// Git's own folder counts as one thing, and as unchanged when only what Git notes down
    /// for itself is different.
    fn seen<'n>(
        &self,
        area: Area,
        name: &Raw,
        seen: Option<&'n Node>,
        now: Option<&'n Node>,
    ) -> Done<Option<&'n Node>> {
        if area.inside(name) != Area::Git {
            return Ok(seen);
        }
        if self.plan.history_differs(seen, now)? {
            return Err(CHANGED);
        }
        Ok(now)
    }

    /// What is in a folder. Anything else is like an empty one.
    fn sides(
        &self,
        seen: Option<&Node>,
        now: Option<&Folder>,
        then: Option<&Folder>,
    ) -> Result<Sides<Listing>> {
        let seen = match seen {
            Some(Node::Folder(seen)) => Some(seen),
            _ => None,
        };
        let listing = |folder: Option<&Folder>| match folder {
            Some(folder) => self.plan.view.listing(&folder.listing),
            None => Ok(Listing::default()),
        };
        Ok(Sides {
            seen: listing(seen)?,
            now: listing(now)?,
            then: listing(then)?,
        })
    }

    /// Works in a folder that may be write-protected.
    fn opened<T>(
        &mut self,
        folder: &RecoveryFolder<'a>,
        work: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Done<T> {
        let mode = folder.mode()?;
        let closed = mode & 0o700 != 0o700;
        if closed {
            folder.set_mode(mode | 0o700)?;
        }
        let done = work(self)?;
        if closed {
            self.close(folder, mode)?;
        }
        Ok(done)
    }

    fn close(&mut self, folder: &RecoveryFolder<'a>, mode: u32) -> Done<()> {
        if mode & 0o700 != 0o700 {
            // Afterwards nothing in there can get its name any more.
            self.settle()?;
        }
        folder.set_mode(mode)?;
        Ok(folder.sync()?)
    }

    /// Writes down what stays as it is.
    fn note<T>(&mut self, done: Done<T>) -> Result<Option<T>> {
        match done {
            Ok(done) => Ok(Some(done)),
            Err(stop) => {
                self.skip(tree::shown(&self.path), stop)?;
                Ok(None)
            }
        }
    }

    fn skip(&mut self, path: String, stop: Stop) -> Result<()> {
        match stop {
            Stop::Fail(error) => Err(error),
            Stop::Skip(why) => {
                self.skipped.entry(path).or_insert(why);
                Ok(())
            }
        }
    }

    fn flush(&self, folder: &RecoveryFolder<'a>, before: u64) -> Result<()> {
        if self.changes != before {
            folder.sync().map_err(|_| Error::NoFolder)?;
        }
        Ok(())
    }
}
