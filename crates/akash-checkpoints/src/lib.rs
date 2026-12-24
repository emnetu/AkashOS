//! Earlier versions of a project's files, and the way back to them.
//!
//! Whoever is about to change files keeps them here first. If that fails, the change must
//! not happen. Each project has a volume of its own for this, named after
//! [`Project::identity`], which neither a terminal nor an agent can reach. Contents are
//! stored in sealed pieces, and what is there already takes no more room.
//!
//! Everything here blocks, so call it from a thread that may.

mod drive;
mod marks;
mod plan;
mod preview;
mod progress;
mod restore;
mod room;
mod seal;
mod store;
mod tree;

use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex, PoisonError, RwLock},
    thread,
};

use akash_kernel::{
    KernelError, Project, ProjectReader, ProjectRecovery, RecoveryFolder, SharedKernel,
};
use akash_proto::{
    Checkpoint, CheckpointDoing, CheckpointId, Covers, Interrupted, RestorePreview, RestoreScope,
    Restored,
};
use drive::rough;
use marks::Marks;
use plan::Plan;
use progress::{Meter, Works};
pub use progress::{Waiting, Work};
use restore::Sides;
pub use room::Limits;
use store::{Going, Row, Store};
use tokio::sync::watch;
use tree::{DEEPEST, Node, Walk, Walked, Whole};

/// A larger file isn't kept.
const MOST_FILE_BYTES: usize = 100 << 20;
const BEFORE_RESTORE: &str = "Before going back";
/// What [`Checkpoints::preview`] saves, until something is done with it.
const LOOKED: &str = "When you looked at earlier versions";

/// A sentence for the person. It can hold the name of a file, so it doesn't belong in a log.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("This earlier version isn't there any more.")]
    Gone,
    #[error("{0} wasn't kept in this checkpoint.")]
    NotKept(String),
    #[error("{0} can't be read as a file, so there would be no way back to it.")]
    Unreadable(String),
    #[error("{0} is too large to be kept.")]
    TooLarge(String),
    #[error("The folder of this project can't be read.")]
    NoFolder,
    #[error("This project has too many files to be saved as a whole.")]
    TooMany,
    #[error("AkashOS can't save this project as a whole.")]
    Unsupported,
    /// The disk ran out of room. If this happened during the final sync,
    /// the checkpoint may be visible without being durable.
    #[error("There isn't enough room to keep earlier versions.")]
    Full,
    /// As [`Self::Full`], but found before anything was taken that others may need.
    #[error(
        "Keeping this version takes about {}. The disk has {} left, and AkashOS always leaves {} free.",
        rough(*.needs), rough(*.free), rough(*.last)
    )]
    Short { needs: u64, free: u64, last: u64 },
    #[error("There isn't enough room in the folder of this project.")]
    NoRoom,
    #[error("The earlier versions of this project were kept with another key than this machine's.")]
    Locked,
    #[error("This earlier version is damaged.")]
    Damaged,
    #[error("The earlier versions of this project can't be reached.")]
    Storage,
}

pub type Result<T> = std::result::Result<T, Error>;

/// A file as it was.
#[derive(Clone, PartialEq, Eq)]
pub struct Version {
    pub data: Vec<u8>,
    /// Always false where files have no such bit.
    pub executable: bool,
}

/// One for the whole service, because a volume has one holder at a time.
pub struct Checkpoints {
    kernel: SharedKernel,
    open: Mutex<HashMap<String, Arc<Shelf>>>,
    works: Works,
    limits: Mutex<Limits>,
}

/// One project's store. Empty until it is needed.
type Shelf = RwLock<Option<Store>>;

impl Checkpoints {
    pub fn new(kernel: SharedKernel) -> Self {
        Self {
            kernel,
            open: Mutex::default(),
            works: Works::default(),
            limits: Mutex::default(),
        }
    }

    /// How much is kept from now on. What is too much goes with the next one that is kept.
    pub fn limit(&self, limits: Limits) {
        *self.limits.lock().unwrap_or_else(PoisonError::into_inner) = limits;
    }

    fn limits(&self) -> Limits {
        *self.limits.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The projects that are being saved or put back, and how far each of them is. When one
    /// waits for another, both are here.
    pub fn works(&self) -> watch::Receiver<Vec<Work>> {
        self.works.subscribe()
    }

    /// For whoever lets a project wait before one of the calls that work on all of it.
    pub fn waiting(&self, project: &dyn Project) -> Waiting {
        Waiting(Meter::new(&self.works, project.identity()))
    }

    /// Keeps these files exactly as they are now, also that one isn't there.
    /// Success confirms the entire checkpoint is on disk. If the final sync fails,
    /// a complete checkpoint may still appear on reopening. The caller must still
    /// stop the change it was about to make.
    ///
    /// `note` is one line that says what is about to happen.
    pub fn keep(
        &self,
        project: &dyn Project,
        paths: &[String],
        note: &str,
    ) -> Result<CheckpointId> {
        self.keep_with(project, paths, note, None)
    }

    /// Keeps one file that is about to become `next`, so that [`Self::before`] can find it.
    pub fn keep_before(
        &self,
        project: &dyn Project,
        path: &str,
        next: &[u8],
        note: &str,
    ) -> Result<CheckpointId> {
        self.keep_with(project, &[path.into()], note, Some(next))
    }

    fn keep_with(
        &self,
        project: &dyn Project,
        paths: &[String],
        note: &str,
        next: Option<&[u8]>,
    ) -> Result<CheckpointId> {
        let mut reader = project.reader();
        self.on(project.identity(), true, |store| {
            let number = store.write(|change| {
                let mut row = Row {
                    at_ms: self.kernel.now_ms(),
                    note: note.into(),
                    files: Vec::with_capacity(paths.len()),
                    became: None,
                    by_hand: false,
                    whole: None,
                };
                for path in paths {
                    let found = read(&mut reader, path)?;
                    // Otherwise the way back would end at a save that changed nothing.
                    if let Some(next) = next
                        && found.as_ref().is_none_or(|found| found.data != next)
                    {
                        row.became = Some(change.became(path, next));
                    }
                    let file = found.map(|found| change.file(&found.data, found.executable));
                    row.files.push((path.clone(), file.transpose()?));
                }
                change.checkpoint(&*self.kernel, &row)
            })?;
            let now_ms = self.kernel.now_ms();
            if room::is_too_much(store, self.limits(), now_ms).unwrap_or(false) {
                self.make_room_later(project);
            }
            Ok(id(project, number))
        })
    }

    /// Whoever saves a file doesn't wait for this.
    fn make_room_later(&self, project: &dyn Project) {
        let shelf = self.shelf(project.identity());
        let (limits, now_ms) = (self.limits(), self.kernel.now_ms());
        thread::spawn(move || {
            let store = shelf.read().unwrap_or_else(PoisonError::into_inner);
            // Whoever saves all of the project does the same at the end.
            if let Some(store) = &*store
                && let Some(_saving) = store.try_saving()
            {
                make_room(store, limits, now_ms);
            }
        });
    }

    /// Saves the whole project as it is now: every file, also the hidden ones and those Git
    /// ignores, and what Git itself stores. What is left out is named in the answer.
    /// Only success confirms durability. After a failed final sync, retrying the
    /// unchanged project can return the checkpoint that was already written.
    ///
    /// When nothing changed since the newest one, that one is the answer. Files that change
    /// meanwhile are read again, so this can run while someone works.
    pub fn save(&self, project: &dyn Project, note: &str) -> Result<Checkpoint> {
        self.save_whole(project, note, false)
    }

    /// The same for a person who asks for it. That one stays, see [`Self::stay`], so another
    /// one is only the answer when it does too.
    pub fn save_by_hand(&self, project: &dyn Project, note: &str) -> Result<Checkpoint> {
        self.save_whole(project, note, true)
    }

    fn save_whole(&self, project: &dyn Project, note: &str, by_hand: bool) -> Result<Checkpoint> {
        self.on_whole(project, |store, marks, folder, meter| {
            let (number, row) = self.save_in(store, marks, folder, (note, by_hand), meter)?;
            make_room(store, self.limits(), self.kernel.now_ms());
            Ok(shown(project, number, row))
        })
    }

    /// Whether a checkpoint stays until the person says otherwise. All others go when room
    /// is needed.
    pub fn stay(
        &self,
        project: &dyn Project,
        checkpoint: &CheckpointId,
        stays: bool,
    ) -> Result<()> {
        let number = number(project, checkpoint)?;
        self.on(project.identity(), false, |store| {
            store.write(|change| {
                let mut row = change.row(number)?;
                row.by_hand = stays;
                change.describe(&*self.kernel, number, &row)
            })
        })
    }

    /// What going back to a checkpoint would do. This saves what is there now, but changes
    /// none of it.
    pub fn preview(
        &self,
        project: &dyn Project,
        to: &CheckpointId,
        scope: &RestoreScope,
    ) -> Result<RestorePreview> {
        let (to, history) = (number(project, to)?, history(scope)?);
        self.on_whole(project, |store, marks, folder, meter| {
            let (seen, now) = self.save_in(store, marks, folder, (LOOKED, false), meter)?;
            store.use_now([to, seen]);
            let view = store.view()?;
            let (now, then) = (whole(now)?, whole(view.row(to)?)?);
            let plan = Plan {
                view: &view,
                history,
            };
            preview::preview(&plan, folder, id(project, seen), &now, &then)
        })
    }

    /// Goes back to a checkpoint, as far as [`Self::preview`] has shown it: `seen` comes
    /// from there, and what somebody changed since stays. What is there now is saved first,
    /// so going back to [`Restored::undo`] undoes this.
    ///
    /// Close the terminals of the project before. If this is interrupted, [`Self::list`]
    /// says so, and going to either of the two checkpoints makes the project whole again.
    pub fn restore(
        &self,
        project: &dyn Project,
        to: &CheckpointId,
        seen: &CheckpointId,
        scope: &RestoreScope,
    ) -> Result<Restored> {
        let (to, seen) = (number(project, to)?, number(project, seen)?);
        let history = history(scope)?;
        let recovery = self.recovery(project)?;
        self.on_whole(project, |store, marks, folder, meter| {
            let _going_back = store.go_back();
            let (undo, now) = self.save_in(store, marks, folder, (BEFORE_RESTORE, false), meter)?;
            meter.start(CheckpointDoing::GoingBack {
                to: id(project, to),
            });
            let view = store.view()?;
            let root = |number| Ok::<_, Error>(whole(view.row(number)?)?.root);
            let roots = Sides {
                seen: root(seen)?,
                now: whole(now)?.root,
                then: root(to)?,
            };
            let before = view.going()?;
            let going = match &before {
                // What was there before that one is still the way to undo both.
                Some(before) if to == before.from || to == before.to => Going {
                    history: history || before.history,
                    ..before.clone()
                },
                _ => Going {
                    from: undo,
                    to,
                    history: history || before.as_ref().is_some_and(|before| before.history),
                },
            };
            let plan = Plan {
                view: &view,
                history,
            };
            // Those that couldn't be cleared.
            let old_drafts = view.drafts()?;
            let mut drafts = old_drafts.clone();
            if !drafts.iter().any(|it| it == recovery.drafts()) {
                drafts.push(recovery.drafts().into());
            }
            let done = if roots.now == roots.then {
                Restored {
                    undo: id(project, undo),
                    files: 0,
                    skipped: Vec::new(),
                    skipped_count: 0,
                }
            } else {
                meter.all(preview::amount(&plan, folder, &roots.now, &roots.then)?);
                store.write(|change| {
                    change.drafts(&drafts)?;
                    change.going(Some(&going))
                })?;
                restore::restore(&plan, folder, id(project, undo), &roots, meter)?
            };

            // Without the history, what was half done to it still is.
            let left =
                before.filter(|before| before.history && !history && roots.now != roots.then);
            // A draft whose removal failed counts as skipped.
            let drafts = match done.skipped_count {
                0 => old_drafts,
                _ => drafts,
            };
            store.write(|change| {
                change.drafts(&drafts)?;
                change.going(left.as_ref())
            })?;
            store.use_now([to, undo]);
            make_room(store, self.limits(), self.kernel.now_ms());
            Ok(done)
        })
    }

    /// Leaves the project as an interrupted [`Self::restore`] left it, so [`Self::list`]
    /// stops saying so.
    pub fn dismiss(&self, project: &dyn Project) -> Result<()> {
        let recovery = self.recovery(project);
        let dismissed = self.on(project.identity(), false, |store| {
            // One that is still on its way needs its marker.
            let _saving = store.saving.lock().unwrap_or_else(PoisonError::into_inner);
            if let Ok(recovery) = &recovery {
                clear(store, recovery)?;
            }
            store.write(|change| change.going(None))
        });
        match dismissed {
            Err(Error::Gone) => Ok(()),
            dismissed => dismissed,
        }
    }

    /// Runs `work` while nobody else saves this project or brings it back.
    fn on_whole<T>(
        &self,
        project: &dyn Project,
        work: impl FnOnce(&Store, &mut Marks, &RecoveryFolder, &Meter) -> Result<T>,
    ) -> Result<T> {
        let recovery = self.recovery(project)?;
        let folder = recovery.root().map_err(|_| Error::NoFolder)?;
        let meter = Meter::new(&self.works, project.identity());
        self.on(project.identity(), true, |store| {
            let mut marks = store.saving.lock().unwrap_or_else(PoisonError::into_inner);
            meter.start(CheckpointDoing::Saving);
            clear(store, &recovery)?;
            work(store, &mut marks, &folder, &meter)
        })
    }

    fn recovery(&self, project: &dyn Project) -> Result<ProjectRecovery> {
        let recovery = self.kernel.recovery(project.identity());
        recovery.ok_or(Error::Unsupported)
    }

    /// The caller holds [`Store::saving`]. For going back it only matters what is there and
    /// not when, so then any checkpoint of it is the answer.
    fn save_in(
        &self,
        store: &Store,
        marks: &mut Marks,
        folder: &RecoveryFolder,
        (note, by_hand): (&str, bool),
        meter: &Meter,
    ) -> Result<(u64, Row)> {
        let rows = store.view()?.rows()?;
        let wholes = |(number, row): &(u64, Row)| Some((*number, row.whole.clone()?));
        let newest = rows.iter().find_map(wholes);
        let at_ms = self.kernel.now_ms();
        let walk = Walk::new(store, marks, at_ms, meter)?;
        meter.all(match &newest {
            Some((_, whole)) => whole.inside.amount(),
            None => tree::count(folder)?,
        });
        let saved = walk.save(folder, newest.as_ref().map(|(_, whole)| whole.root))?;
        let Walked { whole, rest, needs } = saved.ok_or(Error::NoFolder)?;
        let newest = newest.map(|(number, _)| number);
        let same = |row: &Row| row.whole.as_ref().is_some_and(|it| it.root == whole.root);
        // Something follows from that look, so it gets another name and time.
        let looked = rows
            .first()
            .filter(|(_, row)| note != LOOKED && is_look(row) && same(row));
        let looked = looked.map(|(number, _)| *number);
        let found = rows.into_iter().find(|(number, row)| {
            let will_do = match note {
                LOOKED => true,
                _ if is_look(row) => false,
                BEFORE_RESTORE => true,
                _ => Some(*number) == newest && (row.by_hand || !by_hand),
            };
            will_do && same(row)
        });
        if looked.is_none()
            && let Some((number, row)) = found
        {
            // Repairs what was damaged of it. Usually, nothing is left.
            if !rest.is_empty() {
                store.write(|change| change.pieces(&rest))?;
            }
            return Ok((number, row));
        }
        let row = Row {
            at_ms,
            note: note.into(),
            files: Vec::new(),
            became: None,
            by_hand,
            whole: Some(whole),
        };
        let written = store.write(|change| {
            change.pieces(&rest)?;
            match looked {
                // Unless a file was saved meanwhile, or the person kept it.
                Some(number) if change.newest()? == looked && is_look(&change.row(number)?) => {
                    change.describe(&*self.kernel, number, &row)?;
                    Ok(number)
                }
                _ => change.checkpoint(&*self.kernel, &row),
            }
        });
        match written {
            Ok(number) => Ok((number, row)),
            Err(Error::Short { .. }) => Err(store.short(needs)),
            Err(error) => Err(error),
        }
    }

    /// All checkpoints of a project, the newest first.
    pub fn list(&self, project: &dyn Project) -> Result<Vec<Checkpoint>> {
        let listed = self.on(project.identity(), false, |store| {
            // Read before the marker, which nobody writes until all is saved.
            let on_its_way = store.is_going_back();
            let view = store.view()?;
            let going = view.going()?.filter(|_| !on_its_way);
            Ok((view.rows()?, going, view.gone()?))
        });
        let (rows, going, gone) = match listed {
            Err(Error::Gone) => return Ok(Vec::new()),
            listed => listed?,
        };
        // Whoever looked doesn't see that one, so it can't say anything.
        let next = gone.and_then(|gone| {
            let newer = rows.iter().take_while(|(number, _)| *number > gone);
            newer
                .filter(|(_, row)| !is_look(row))
                .last()
                .map(|(number, _)| *number)
        });
        let shown = rows.into_iter().map(|(number, row)| Checkpoint {
            interrupted: going
                .as_ref()
                .filter(|going| going.from == number)
                .map(|going| Interrupted {
                    to: id(project, going.to),
                    scope: match going.history {
                        true => RestoreScope::FilesAndHistory,
                        false => RestoreScope::Files,
                    },
                }),
            older_gone: Some(number) == next,
            ..shown(project, number, row)
        });
        Ok(shown.collect())
    }

    /// The newest checkpoint of what this file was before it became `now`. `None` when it
    /// got there in another way than through [`Self::keep_before`].
    pub fn before(
        &self,
        project: &dyn Project,
        path: &str,
        now: &[u8],
    ) -> Result<Option<CheckpointId>> {
        match self.on(project.identity(), false, |store| store.before(path, now)) {
            Err(Error::Gone) => Ok(None),
            found => Ok(found?.map(|number| id(project, number))),
        }
    }

    /// What this file was. `None` when it wasn't there. It is an error when the checkpoint
    /// doesn't cover this file.
    pub fn version(&self, checkpoint: &CheckpointId, path: &str) -> Result<Option<Version>> {
        let (identity, number) = parts(checkpoint)?;
        self.on(identity, false, |store| {
            let view = store.view()?;
            let row = view.row(number)?;
            if let Some(whole) = &row.whole {
                return match tree::find(&view, whole.root, path)? {
                    None => Ok(None),
                    Some(Node::File(file)) => Ok(Some(Version {
                        data: view.contents(file.bytes, &file.pieces)?,
                        executable: file.mode & 0o100 != 0,
                    })),
                    Some(_) => Err(Error::NotKept(path.into())),
                };
            }
            let kept = row.files.iter().find(|(kept, _)| kept == path);
            let (_, file) = kept.ok_or_else(|| Error::NotKept(path.into()))?;
            let version = |file: &store::File| {
                Ok(Version {
                    data: view.contents(file.bytes, &file.pieces)?,
                    executable: file.executable,
                })
            };
            file.as_ref().map(version).transpose()
        })
    }

    /// Nobody will ask for it again. Does nothing when it is gone already.
    pub fn forget(&self, checkpoint: &CheckpointId) -> Result<()> {
        let (identity, number) = parts(checkpoint)?;
        let forgotten = self.on(identity, false, |store| {
            store.write(|change| change.remove(number))?;
            // While a project is saved, its pieces have to stay for the next one to tidy up.
            match store.try_saving() {
                Some(_saving) => room::tidy(store),
                None => Ok(()),
            }
        });
        match forgotten {
            Err(Error::Gone) => Ok(()),
            forgotten => forgotten,
        }
    }

    fn shelf(&self, project: &str) -> Arc<Shelf> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.entry(project.into()).or_default().clone()
    }

    /// [`Error::Gone`] when nothing was ever kept for this project and `create` is false.
    fn on<T>(
        &self,
        project: &str,
        create: bool,
        work: impl FnOnce(&Store) -> Result<T>,
    ) -> Result<T> {
        let shelf = self.shelf(project);
        loop {
            let store = shelf.read().unwrap_or_else(PoisonError::into_inner);
            if let Some(store) = store.as_ref().filter(|store| !store.has_failed()) {
                return work(store);
            }
            drop(store);
            let mut store = shelf.write().unwrap_or_else(PoisonError::into_inner);
            // Someone else may have opened it anew already.
            if store.as_ref().is_none_or(Store::has_failed) {
                // A volume has one holder at a time.
                *store = None;
                let opened = Store::open(&*self.kernel, project, create)?;
                *store = Some(opened.ok_or(Error::Gone)?);
            }
        }
    }
}

/// What was kept is kept, also when this fails. Then it is tried again with the next one.
fn make_room(store: &Store, limits: Limits, now_ms: i64) {
    if let Err(error) = room::make_room(store, limits, now_ms) {
        tracing::warn!(%error, "could not make room for more checkpoints");
    }
}
/// Removes what an interrupted [`Checkpoints::restore`] left half done. What can't be removed
/// now is tried again the next time.
fn clear(store: &Store, recovery: &ProjectRecovery) -> Result<()> {
    let drafts = store.view()?.drafts()?;
    if !drafts.is_empty() && recovery.clear(&drafts, DEEPEST).is_ok() {
        store.write(|change| change.drafts(&[]))?;
    }
    Ok(())
}

/// `None` when there is no such file. Anything else that isn't one is an error, because
/// nobody could bring it back.
fn read(reader: &mut ProjectReader, path: &str) -> Result<Option<Version>> {
    use io::ErrorKind::{FileTooLarge, NotADirectory, NotFound};
    match reader.read_private(path, MOST_FILE_BYTES) {
        Ok((data, executable)) => Ok(Some(Version {
            data,
            executable: executable.unwrap_or_default(),
        })),
        Err(e) => match e.kind() {
            NotFound | NotADirectory => Ok(None),
            FileTooLarge => Err(Error::TooLarge(path.into())),
            _ => Err(Error::Unreadable(path.into())),
        },
    }
}

fn id(project: &dyn Project, number: u64) -> CheckpointId {
    CheckpointId(format!("{}-{number}", project.identity()))
}

/// Nothing has followed from the look that saved this.
fn is_look(row: &Row) -> bool {
    row.note == LOOKED && !row.by_hand
}

fn shown(project: &dyn Project, number: u64, row: Row) -> Checkpoint {
    Checkpoint {
        id: id(project, number),
        at_ms: row.at_ms,
        by_look: is_look(&row),
        note: row.note,
        covers: match row.whole {
            Some(Whole { inside, .. }) => Covers::Project {
                files: inside.files,
                bytes: inside.bytes,
                not_saved: inside.not_saved,
                not_saved_count: inside.not_saved_count,
            },
            None => Covers::Files {
                paths: row.files.into_iter().map(|(path, _)| path).collect(),
            },
        },
        by_hand: row.by_hand,
        older_gone: false,
        interrupted: None,
    }
}

/// Its number, if it belongs to this project.
fn number(project: &dyn Project, checkpoint: &CheckpointId) -> Result<u64> {
    match parts(checkpoint)? {
        (identity, number) if identity == project.identity() => Ok(number),
        _ => Err(Error::Gone),
    }
}

fn whole(row: Row) -> Result<Whole> {
    row.whole.ok_or(Error::Gone)
}

fn history(scope: &RestoreScope) -> Result<bool> {
    match scope {
        RestoreScope::Files => Ok(false),
        RestoreScope::FilesAndHistory => Ok(true),
        RestoreScope::File { path } => Err(Error::NotKept(path.clone())),
    }
}

fn parts(checkpoint: &CheckpointId) -> Result<(&str, u64)> {
    let (project, number) = checkpoint.0.rsplit_once('-').ok_or(Error::Gone)?;
    let plain = project.len() == 64
        && project
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    match number.parse() {
        Ok(number) if plain => Ok((project, number)),
        _ => Err(Error::Gone),
    }
}

impl From<KernelError> for Error {
    fn from(error: KernelError) -> Self {
        match error {
            KernelError::Storage(e) if full(&e) => Self::Full,
            error => {
                tracing::error!(%error, "could not reach the checkpoints of a project");
                Self::Storage
            }
        }
    }
}

macro_rules! from_redb {
    ($($error:ident)*) => {
        $(impl From<redb::$error> for Error {
            fn from(error: redb::$error) -> Self {
                match redb::Error::from(error) {
                    redb::Error::Io(e) if full(&e) => Self::Full,
                    error => {
                        tracing::error!(%error, "could not use the checkpoints of a project");
                        Self::Storage
                    }
                }
            }
        })*
    };
}

from_redb!(DatabaseError TransactionError TableError StorageError CommitError SetDurabilityError);

fn full(error: &io::Error) -> bool {
    use io::ErrorKind::{QuotaExceeded, StorageFull};
    matches!(error.kind(), StorageFull | QuotaExceeded)
}
