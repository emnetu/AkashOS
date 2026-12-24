//! A whole project as it was at one moment: one listing for each folder, stored like any
//! other piece. A folder in which nothing changed costs nothing again.

use std::{
    collections::{BTreeMap, HashSet},
    ffi::{OsStr, OsString},
    io::{self, ErrorKind, Read},
    mem,
};

use akash_kernel::{Fingerprint, RecoveryFile, RecoveryFolder, RecoveryKind};
use akash_proto::{NotSaved, NotSavedWhy};
use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    marks::{Mark, Marks},
    progress::{Amount, Meter},
    room::room_for,
    seal::{LONGER, Name},
    store::{PIECE, Store, View},
};

/// Files of this size are usually made by a program. Git's own have no such limit, because
/// all of a project's history can be in one.
const MOST_FILE_BYTES: u64 = 100 << 20;
pub(crate) const MOST_ENTRIES: usize = 500_000;
pub(crate) const DEEPEST: usize = 128;
/// How much is written at once. A single file that is saved meanwhile waits for one of these.
const BATCH: usize = 16 << 20;
/// How often something that changes meanwhile is read.
const ATTEMPTS: usize = 3;
/// More are counted, but not named.
pub(crate) const MOST_NAMED: usize = 1_000;
const CACHE_TAG: &[u8; 43] = b"Signature: 8a477f597d28d172789f06886806bc55";

/// A name as the file system has it. On Unix, it can be any bytes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(from = "Written", into = "Written")]
pub(crate) struct Raw(pub Vec<u8>);

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Written {
    Text(String),
    Bytes(Vec<u8>),
}

impl From<Raw> for Written {
    fn from(name: Raw) -> Self {
        String::from_utf8(name.0).map_or_else(|e| Self::Bytes(e.into_bytes()), Self::Text)
    }
}

impl From<Written> for Raw {
    fn from(name: Written) -> Self {
        match name {
            Written::Text(text) => Self(text.into_bytes()),
            Written::Bytes(bytes) => Self(bytes),
        }
    }
}

impl Raw {
    /// `None` for a name on Windows that isn't valid Unicode.
    pub fn new(name: &OsStr) -> Option<Self> {
        raw(name).map(|name| Self(name.into()))
    }

    /// `None` for one that comes from another system and can't be a name on this one.
    pub fn os(&self) -> Option<&OsStr> {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            Some(OsStr::from_bytes(&self.0))
        }
        #[cfg(not(unix))]
        std::str::from_utf8(&self.0).ok().map(OsStr::new)
    }

    /// For people. Not every name can be shown as it is.
    pub fn shown(&self) -> String {
        let Ok(name) = std::str::from_utf8(&self.0) else {
            return self.0.escape_ascii().to_string();
        };
        // Some of these turn the text around, so that a name reads like another one.
        let hides = |c: char| {
            c.is_control()
                || matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        };
        let mut shown = String::with_capacity(name.len());
        for c in name.chars() {
            if hides(c) {
                shown.extend(c.escape_unicode());
            } else {
                shown.push(c);
            }
        }
        shown
    }
}

/// See [`Raw::new`].
fn raw(name: &OsStr) -> Option<&[u8]> {
    #[cfg(unix)]
    return Some(std::os::unix::ffi::OsStrExt::as_bytes(name));
    #[cfg(not(unix))]
    name.to_str().map(str::as_bytes)
}

/// What is at one place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Node {
    File(Kept),
    Folder(Folder),
    /// Where it points, as text.
    Link(Raw),
    NotSaved(NotSavedWhy),
}

impl Node {
    pub fn is_folder(&self) -> bool {
        matches!(self, Self::Folder(_))
    }

    /// Whether it can come back exactly as it was. For a folder, that says nothing about
    /// what is in it.
    pub fn is_certain(&self) -> bool {
        match self {
            Self::File(file) => !file.unsettled,
            Self::Folder(_) | Self::Link(_) => true,
            Self::NotSaved(_) => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Folder {
    pub mode: u32,
    pub listing: Name,
}

impl Folder {
    /// Whether its mode changes on the way back. That what is made in here belongs to its
    /// group is no difference by itself, because older checkpoints don't say so.
    pub fn changes_mode(&self, then: &Self) -> bool {
        self.mode & 0o7000 | then.mode != self.mode
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct Kept {
    pub bytes: u64,
    pub mode: u32,
    pub pieces: Vec<Name>,
    /// It never stood still, so this can be a mixture of two versions.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsettled: bool,
}

/// What is in one folder, sorted by name.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Listing(pub Vec<(Raw, Node)>);

impl Listing {
    pub fn get(&self, name: &[u8]) -> Option<&Node> {
        let at = self.0.binary_search_by(|(other, _)| other.0[..].cmp(name));
        Some(&self.0[at.ok()?].1)
    }

    pub fn names(&self) -> impl Iterator<Item = &Raw> {
        self.0.iter().map(|(name, _)| name)
    }
}

/// A whole project, as the description of its checkpoint has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Whole {
    pub root: Name,
    pub inside: Inside,
}

/// What is in a folder and everything below it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Inside {
    pub files: u64,
    pub bytes: u64,
    /// The first of them, and how many there are.
    pub not_saved: Vec<NotSaved>,
    pub not_saved_count: u64,
}

impl Inside {
    pub fn amount(&self) -> Amount {
        Amount {
            files: self.files,
            bytes: self.bytes,
        }
    }

    fn add(&mut self, other: Self) {
        self.files += other.files;
        self.bytes += other.bytes;
        self.not_saved.extend(other.not_saved);
        self.not_saved.truncate(MOST_NAMED);
        self.not_saved_count += other.not_saved_count;
    }
}

/// Sealed, each with its name.
pub(crate) type Pieces = Vec<(Name, Vec<u8>)>;

/// A project of which almost everything is stored.
pub(crate) struct Walked {
    pub whole: Whole,
    /// What isn't stored yet. It belongs into the same change as the checkpoint.
    pub rest: Pieces,
    /// How much room all of it takes that wasn't stored before.
    pub needs: u64,
}

/// What a walk found at one place.
struct Found {
    node: Node,
    /// Whether a file has to be read again.
    print: Option<Fingerprint>,
    inside: Inside,
}

impl From<Node> for Found {
    fn from(node: Node) -> Self {
        Self {
            node,
            print: None,
            inside: Inside::default(),
        }
    }
}

impl From<NotSavedWhy> for Found {
    fn from(why: NotSavedWhy) -> Self {
        Node::NotSaved(why).into()
    }
}

/// Goes through a project once and stores what isn't there yet.
pub(crate) struct Walk<'a> {
    store: &'a Store,
    /// Which files don't have to be read.
    marks: &'a mut Marks,
    /// The same for whoever comes after this.
    new_marks: HashSet<Mark>,
    /// When this began.
    at_ms: i64,
    meter: &'a Meter,
    known: HashSet<Name>,
    /// How much room everything takes that isn't stored yet.
    needs: u64,
    /// There isn't that much. From then on everything is only counted, so that the error can
    /// say how much it is.
    full: bool,
    batch: Pieces,
    batch_bytes: usize,
    buffer: Vec<u8>,
    path: Vec<Raw>,
    entries: usize,
}

impl<'a> Walk<'a> {
    pub fn new(
        store: &'a Store,
        marks: &'a mut Marks,
        at_ms: i64,
        meter: &'a Meter,
    ) -> Result<Self> {
        Ok(Self {
            store,
            marks,
            new_marks: HashSet::new(),
            at_ms,
            meter,
            known: store.names()?,
            needs: 0,
            full: false,
            batch: Vec::new(),
            batch_bytes: 0,
            buffer: vec![0; PIECE],
            path: Vec::new(),
            entries: 0,
        })
    }

    /// `None` when the project can't be read. `old` is the root of the newest one: what it
    /// covers stays covered.
    pub fn save(mut self, root: &RecoveryFolder, old: Option<Name>) -> Result<Option<Walked>> {
        let saved = self.folder(root, false, old)?;
        if self.full {
            return Err(self.store.short(self.needs));
        }
        self.marks.replace(self.new_marks);
        Ok(saved.map(|(root, inside)| Walked {
            whole: Whole { root, inside },
            rest: self.batch,
            needs: self.needs,
        }))
    }

    /// `git` is whether this is inside of Git's own folder. `None` when it can't be listed.
    fn folder(
        &mut self,
        folder: &RecoveryFolder,
        git: bool,
        old: Option<Name>,
    ) -> Result<Option<(Name, Inside)>> {
        let Some(mut entries) = self.entries(folder)? else {
            return Ok(None);
        };
        let old = old.map(|old| self.listing(&old)).transpose()?;
        let old = old.unwrap_or_default();
        self.entries += entries.len();
        let mut found = BTreeMap::new();
        for _ in 0..ATTEMPTS {
            let mut before = mem::take(&mut found);
            for (name, kind) in &entries {
                let old = raw(name).and_then(|name| old.get(name));
                let here = self.entry(folder, name, *kind, git, old, before.remove(name))?;
                found.extend(here.map(|here| (name.clone(), here)));
            }
            // What vanished can be in something that is new: Git writes a new pack before it
            // removes what is in it.
            let Some(now) = self.entries(folder)? else {
                return Ok(None);
            };
            if now == entries {
                break;
            }
            entries = now;
        }

        let mut inside = Inside::default();
        let mut listing = Vec::with_capacity(found.len());
        for (name, here) in found {
            inside.add(here.inside);
            let why = match &here.node {
                Node::NotSaved(why) => Some(*why),
                Node::File(file) => {
                    inside.files += 1;
                    inside.bytes += file.bytes;
                    file.unsettled.then_some(NotSavedWhy::Changing)
                }
                _ => None,
            };
            match (Raw::new(&name), why) {
                (Some(name), None) => listing.push((name, here.node)),
                (Some(name), Some(why)) => {
                    inside.add(self.not_saved(&name, why));
                    listing.push((name, here.node));
                }
                // It can't be written down, so it can only be named.
                (None, _) => {
                    let shown = Raw(name.to_string_lossy().into_owned().into());
                    inside.add(self.not_saved(&shown, NotSavedWhy::Unreadable));
                }
            }
        }
        let bytes = serde_json::to_vec(&Listing(listing)).map_err(|_| Error::Damaged)?;
        Ok(Some((self.piece(&bytes)?, inside)))
    }

    /// In the order in which to read them. `None` when they can't be listed.
    fn entries(&self, folder: &RecoveryFolder) -> Result<Option<Vec<(OsString, RecoveryKind)>>> {
        match folder.entries(MOST_ENTRIES.saturating_sub(self.entries)) {
            Ok(mut entries) => {
                let turn = |name: &OsStr| turn(name.as_encoded_bytes());
                entries.sort_by(|(a, _), (b, _)| (turn(a), a).cmp(&(turn(b), b)));
                Ok(Some(entries))
            }
            Err(e) if e.kind() == ErrorKind::FileTooLarge => Err(Error::TooMany),
            Err(_) => Ok(None),
        }
    }

    /// `None` when it isn't there any more.
    fn entry(
        &mut self,
        folder: &RecoveryFolder,
        name: &OsStr,
        kind: RecoveryKind,
        git: bool,
        old: Option<&Node>,
        before: Option<Found>,
    ) -> Result<Option<Found>> {
        let failed = |e: io::Error| match e.kind() {
            ErrorKind::NotFound => None,
            _ => Some(NotSavedWhy::Unreadable.into()),
        };
        if let Some(why) = left_out(name, kind, git) {
            return Ok(Some(why.into()));
        }
        Ok(match kind {
            RecoveryKind::Folder => {
                if before
                    .as_ref()
                    .is_some_and(|before| before.node.is_folder())
                {
                    return Ok(before);
                }
                match (folder.folder(name), Raw::new(name)) {
                    (Ok(inner), Some(raw)) if self.path.len() < DEEPEST => {
                        self.path.push(raw);
                        let inner = self.inner(&inner, git || name == ".git", old);
                        self.path.pop();
                        Some(inner?)
                    }
                    (Err(e), _) => failed(e),
                    _ => Some(NotSavedWhy::Unreadable.into()),
                }
            }
            RecoveryKind::File => self.file(folder, name, git, old, before)?,
            RecoveryKind::Link => match folder.link(name) {
                Ok((to, _)) => {
                    let to = Raw::new(&to).map(Node::Link);
                    Some(to.unwrap_or(Node::NotSaved(NotSavedWhy::Unreadable)).into())
                }
                Err(e) => failed(e),
            },
            RecoveryKind::Other => Some(NotSavedWhy::Special.into()),
        })
    }

    fn inner(&mut self, folder: &RecoveryFolder, git: bool, old: Option<&Node>) -> Result<Found> {
        let old = match old {
            Some(Node::Folder(old)) => Some(old.listing),
            _ => None,
        };
        // A tag that appears later must not make a folder disappear from the next checkpoint.
        if !git && old.is_none() && is_cache(folder) {
            return Ok(NotSavedWhy::Cache.into());
        }
        let Ok(mode) = folder.mode() else {
            return Ok(NotSavedWhy::Unreadable.into());
        };
        Ok(match self.folder(folder, git, old)? {
            Some((listing, inside)) => Found {
                node: Node::Folder(Folder { mode, listing }),
                print: None,
                inside,
            },
            None => NotSavedWhy::Unreadable.into(),
        })
    }

    fn file(
        &mut self,
        folder: &RecoveryFolder,
        name: &OsStr,
        git: bool,
        old: Option<&Node>,
        before: Option<Found>,
    ) -> Result<Option<Found>> {
        let most = most_bytes(git);
        let is_new = before.is_none();
        if is_new
            && let Some(Node::File(old)) = old
            && let Ok(print) = folder.look(name)
            && let mark = self.marks.mark(&print, old)
            && self.marks.has(&mark)
        {
            self.new_marks.insert(mark);
            self.meter.add(Amount {
                files: 1,
                bytes: old.bytes,
            });
            return Ok(Some(Found {
                print: Some(print),
                ..Node::File(old.clone()).into()
            }));
        }
        let mut read = None;
        for _ in 0..ATTEMPTS {
            let mut file = match folder.open(name) {
                Ok(file) => file,
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                Err(_) => return Ok(Some(NotSavedWhy::Unreadable.into())),
            };
            if matches!(&before, Some(before) if before.print.as_ref().is_some_and(|it| file.is(it)))
            {
                return Ok(before);
            }
            if file.size() > most {
                return Ok(Some(NotSavedWhy::TooLarge.into()));
            }
            let shows_changes = file.shows_changes(self.at_ms);
            let Some(mut saved) = self.contents(&mut file)? else {
                return Ok(Some(NotSavedWhy::Unreadable.into()));
            };
            let print = file.settled().ok().flatten();
            let print = print.filter(|_| saved.bytes == file.size());
            saved.unsettled = print.is_none();
            if let Some(print) = &print
                && shows_changes
            {
                self.new_marks.insert(self.marks.mark(print, &saved));
            }
            let settled = print.is_some();
            read = Some(Found {
                print,
                ..Node::File(saved).into()
            });
            if settled {
                break;
            }
        }
        if is_new {
            self.meter.add(Amount { files: 1, bytes: 0 });
        }
        Ok(read)
    }

    /// `None` when it can't be read.
    fn contents(&mut self, file: &mut RecoveryFile) -> Result<Option<Kept>> {
        let mut saved = Kept {
            bytes: 0,
            mode: file.mode(),
            pieces: Vec::new(),
            unsettled: false,
        };
        let mut buffer = mem::take(&mut self.buffer);
        // What was added since it was opened shows in `settled`.
        while saved.bytes < file.size() {
            let Ok(read) = fill(file, &mut buffer) else {
                self.buffer = buffer;
                return Ok(None);
            };
            if read == 0 {
                break;
            }
            saved.bytes += read as u64;
            saved.pieces.push(self.piece(&buffer[..read])?);
            self.meter.add(Amount {
                files: 0,
                bytes: read as u64,
            });
        }
        self.buffer = buffer;
        Ok(Some(saved))
    }

    fn piece(&mut self, bytes: &[u8]) -> Result<Name> {
        let name = self.store.keys.name(&[bytes]);
        if self.known.insert(name) {
            self.needs += room_for(bytes.len() as u32 + LONGER);
            if self.full {
                return Ok(name);
            }
            let sealed = self.store.keys.seal(&name, bytes);
            self.batch_bytes += sealed.len();
            self.batch.push((name, sealed));
            if self.batch_bytes >= BATCH {
                self.batch_bytes = 0;
                match self.store.add(&mem::take(&mut self.batch)) {
                    Err(Error::Short { .. }) => self.full = true,
                    added => added?,
                }
            }
        }
        Ok(name)
    }

    /// Nothing when it is damaged. Whatever is found from then on is stored again, because
    /// nobody knows what else is damaged below it.
    fn listing(&mut self, name: &Name) -> Result<Listing> {
        match self.store.view()?.listing(name) {
            Err(Error::Damaged) => {
                self.known.clear();
                Ok(Listing::default())
            }
            listing => listing,
        }
    }

    fn not_saved(&self, name: &Raw, why: NotSavedWhy) -> Inside {
        let path = shown(self.path.iter().chain([name]));
        Inside {
            not_saved: vec![NotSaved { path, why }],
            not_saved_count: 1,
            ..Inside::default()
        }
    }
}

/// About how much a first [`Walk`] has to read.
pub(crate) fn count(root: &RecoveryFolder) -> Result<Amount> {
    fn within(
        folder: &RecoveryFolder,
        git: bool,
        depth: usize,
        left: &mut usize,
    ) -> Result<Amount> {
        let entries = match folder.sizes(*left) {
            Err(e) if e.kind() == ErrorKind::FileTooLarge => return Err(Error::TooMany),
            entries => entries.unwrap_or_default(),
        };
        *left -= entries.len();
        let mut sum = Amount::default();
        for (name, kind, bytes) in entries {
            if left_out(&name, kind, git).is_some() {
                continue;
            }
            match kind {
                RecoveryKind::File if bytes <= most_bytes(git) => {
                    sum += Amount { files: 1, bytes };
                }
                RecoveryKind::Folder if depth < DEEPEST => {
                    let git = git || name == ".git";
                    if let Ok(inner) = folder.folder(&name)
                        && (git || !is_cache(&inner))
                    {
                        sum += within(&inner, git, depth + 1, left)?;
                    }
                }
                _ => {}
            }
        }
        Ok(sum)
    }
    within(root, false, 0, &mut MOST_ENTRIES.clone())
}

/// Why something isn't saved, as far as its name and its kind tell.
fn left_out(name: &OsStr, kind: RecoveryKind, git: bool) -> Option<NotSavedWhy> {
    match kind {
        RecoveryKind::Folder if name == "node_modules" && !git => Some(NotSavedWhy::Packages),
        RecoveryKind::File if git && name.as_encoded_bytes().ends_with(b".lock") => {
            Some(NotSavedWhy::Busy)
        }
        RecoveryKind::Other => Some(NotSavedWhy::Special),
        _ => None,
    }
}

fn most_bytes(git: bool) -> u64 {
    if git { u64::MAX } else { MOST_FILE_BYTES }
}

pub(crate) fn shown<'a>(path: impl IntoIterator<Item = &'a Raw>) -> String {
    let names: Vec<_> = path.into_iter().map(Raw::shown).collect();
    names.join("/")
}

/// What was at this path, with `/` between the names.
pub(crate) fn find(view: &View, root: Name, path: &str) -> Result<Option<Node>> {
    let mut node = Node::Folder(Folder {
        mode: 0,
        listing: root,
    });
    for name in path.split('/') {
        let Node::Folder(folder) = node else {
            // Nobody knows what is in something that wasn't saved.
            let unknown = matches!(node, Node::NotSaved(_));
            return Ok(unknown.then_some(node));
        };
        match view.listing(&folder.listing)?.get(name.as_bytes()) {
            Some(found) => node = found.clone(),
            None => return Ok(None),
        }
    }
    Ok(Some(node))
}

/// When something is read, compared with what is beside it. Git writes an object before
/// anything points to it, and a new pack before it removes what is in it. So the pointers
/// come first and the packs last, and nothing that is pointed to is missing.
pub(crate) fn turn(name: &[u8]) -> u8 {
    match name {
        b"tables.list" => 0,
        b"refs" => 2,
        b"packed-refs" => 3,
        b"objects" => 4,
        b"pack" => 5,
        _ => 1,
    }
}

/// See <https://bford.info/cachedir/>.
fn is_cache(folder: &RecoveryFolder) -> bool {
    let mut start = [0; CACHE_TAG.len()];
    folder
        .open("CACHEDIR.TAG".as_ref())
        .is_ok_and(|mut tag| tag.read_exact(&mut start).is_ok() && start == *CACHE_TAG)
}

pub(crate) fn fill(file: &mut RecoveryFile, buffer: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}
