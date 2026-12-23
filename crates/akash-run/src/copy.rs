//! An agent's copy of a project: the project as it is, with the agent's changes on top.
//!
//! Only what the agent changed is stored, each file with the version it started from.
//! Everything else is read from the project at that moment, through the kernel, which
//! follows no links. Nothing here writes to the project.

use std::{
    collections::BTreeMap,
    io::{self, ErrorKind},
};

use akash_diff::line_diff;
use akash_kernel::{Project, check_project_path, private_project_folder, private_project_path};
use akash_proto::{LeftOutWhy, MayChange, RunAbout, RunId, Unseen};

use crate::{
    Error, given,
    ignored::{Ignored, Unknown, is_left_out},
    may, names,
    store::{Change, Mark, Side, Store, digest_of_text},
    unseen::added,
};

/// Larger files are neither read nor written, and so never applied without a way back.
pub(crate) const FILE_BYTES: usize = 512 << 10;
pub(crate) const CHANGED_FILES: usize = 200;
/// Counts the versions an agent started from as well, because they are kept too.
pub(crate) const CHANGED_BYTES: u64 = 8 << 20;

/// Why the agent doesn't get what it asked for.
#[derive(Debug, Clone, Default)]
pub(crate) struct No {
    /// For the agent: what is wrong, and what it can do instead.
    pub tell: String,
    /// For the person, in one sentence. Never contains the agent's words.
    pub step: String,
    pub path: Option<String>,
    /// What the agent asked for, when it isn't a usable path.
    pub said: Option<String>,
    pub left_out: Option<LeftOutWhy>,
    /// It would have changed the file if the person let it.
    pub wanted: bool,
}

impl No {
    pub fn new(path: &str, step: impl Into<String>, tell: impl Into<String>) -> Self {
        Self {
            tell: tell.into(),
            step: step.into(),
            path: Some(path.into()),
            ..Self::default()
        }
    }

    fn leaving_out(mut self, why: LeftOutWhy) -> Self {
        self.left_out = Some(why);
        self
    }

    fn private(path: &str) -> Self {
        Self::new(
            path,
            "Asked for a file that looks private, and didn't get it.",
            "This looks like it holds a secret. No agent gets it, so work without it.",
        )
        .leaving_out(LeftOutWhy::Private)
    }

    fn ignored(path: &str) -> Self {
        Self::new(
            path,
            "Asked for something your ignore rules leave out, and didn't get it.",
            "The project's ignore rules leave this out. People keep their own settings and \
             passwords in such files, so no agent gets them. Work without it. If the task \
             needs it, say so under not_done: the person can start a task at this file.",
        )
        .leaving_out(LeftOutWhy::Ignored)
    }

    pub fn unknown(path: &str) -> Self {
        Self::new(
            path,
            "Asked for something, but the project's ignore rules can't be read.",
            "The project's ignore rules can't be read, so nobody can tell whether you may have \
             this. Go on without it, and say so when you finish.",
        )
    }

    fn link(path: &str) -> Self {
        Self::new(
            path,
            "Asked for something that is a link or can't be used safely.",
            "This is a link or has an unsafe name. Links are never followed.",
        )
        .leaving_out(LeftOutWhy::Unsafe)
    }

    fn folder(path: &str) -> Self {
        Self::new(
            path,
            "Asked for a folder as if it were a file.",
            "This is a folder. Use list_files to see what is in it.",
        )
    }

    fn in_the_way(path: &str, file: &str) -> Self {
        Self::new(
            path,
            "Asked for a folder that is a file.",
            format!("{file} is a file, so nothing can be inside it."),
        )
    }

    fn other_case(path: &str, there: &str) -> Self {
        Self::new(
            path,
            "Used another spelling of a name that is already there.",
            format!("There is no {path}, but there is {there}. Use exactly that name."),
        )
    }

    fn unreadable(path: &str) -> Self {
        Self::new(
            path,
            "Asked for something that could not be read.",
            "This could not be read. Go on without it.",
        )
    }
}

pub(crate) enum Trouble {
    No(Box<No>),
    /// Not the agent's fault: what it does can't be kept.
    Broken(Error),
}

impl From<No> for Trouble {
    fn from(no: No) -> Self {
        Self::No(Box::new(no))
    }
}

impl From<Error> for Trouble {
    fn from(error: Error) -> Self {
        Self::Broken(error)
    }
}

pub(crate) type Tried<T> = std::result::Result<T, Trouble>;

/// The file the agent means, if it is one an agent may use. [`look`] also knows what the project
/// says about it.
pub(crate) fn path_of(asked: &str) -> Tried<String> {
    let path = in_copy(asked)?;
    if private_project_path(path) {
        return Err(No::private(path).into());
    }
    Ok(path.into())
}

/// As [`path_of`], for a folder. Nothing at all means the top one.
pub(crate) fn folder_of(asked: &str) -> Tried<String> {
    let trimmed = asked.trim_end_matches('/');
    if matches!(trimmed, "" | ".") && asked != "/" {
        return Ok(String::new());
    }
    place_of(trimmed)
}

/// As [`path_of`], for something that may be a folder.
pub(crate) fn place_of(asked: &str) -> Tried<String> {
    let path = in_copy(asked)?;
    if private_project_folder(path) {
        return Err(No::private(path).into());
    }
    Ok(path.into())
}

fn in_copy(asked: &str) -> Tried<&str> {
    let path = asked.strip_prefix("./").unwrap_or(asked);
    let odd = |step: &str, tell: &str| No {
        tell: tell.into(),
        step: step.into(),
        said: Some(asked.into()),
        ..No::default()
    };
    if path
        .split(['/', '\\'])
        .any(|name| name.eq_ignore_ascii_case(".git"))
    {
        return Err(odd(
            "Asked for the repository's own data, and didn't get it.",
            "The .git folder is not part of the copy. Work without it.",
        )
        .into());
    }
    if check_project_path(path).is_err() || path.chars().any(names::hidden) {
        return Err(odd(
            "Asked for a path that isn't inside its copy.",
            "This is not a path in the project. Write it from the top folder with / between \
             the parts, for example src/main.rs.",
        )
        .into());
    }
    Ok(path)
}

pub(crate) fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.into()
    } else {
        format!("{folder}/{name}")
    }
}

pub(crate) fn below(folder: &str, path: &str) -> bool {
    folder.is_empty()
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Found {
    Folder,
    File,
    Nothing,
}

/// Why a path in the project can't be used.
pub(crate) enum Obstacle {
    Link,
    /// It probably holds a sign-in or a key, or lies in a folder for them.
    Private,
    /// It is there in another spelling.
    Spelling(String),
    /// Something on the way to it is a file.
    InTheWay(String),
    Unreadable,
}

impl Obstacle {
    fn no(self, path: &str) -> No {
        match self {
            Self::Link => No::link(path),
            Self::Private => No::private(path),
            Self::Spelling(there) => No::other_case(path, &there),
            Self::InTheWay(file) => No::in_the_way(path, &file),
            Self::Unreadable => No::unreadable(path),
        }
    }

    fn sentence(self) -> String {
        match self {
            Self::Link => "It is a link now, or can't be changed safely.".into(),
            Self::Private => "It looks private now, so AkashOS leaves it alone.".into(),
            Self::Spelling(there) => {
                format!("The project has {there}, which differs only in upper and lower case.")
            }
            Self::InTheWay(file) => format!("{file} is a file, so nothing can be inside it."),
            Self::Unreadable => "It can't be read right now.".into(),
        }
    }
}

/// Finds exactly this name in the project, part by part. Asking the filesystem for the whole
/// path instead would also accept other spellings on Windows and macOS.
///
/// Also says whether it is in a folder that only holds what tools built.
pub(crate) fn look(project: &dyn Project, path: &str) -> Result<(Found, bool), Obstacle> {
    let mut folder = String::new();
    let mut built = names::made_by_tools(path);
    let parts: Vec<&str> = path.split('/').collect();
    let mut reader = project.reader();
    for (i, name) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let entries = match reader.scan(&folder) {
            // It was there a moment ago.
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok((Found::Nothing, built)),
            Err(e) if e.kind() == ErrorKind::PermissionDenied => return Err(Obstacle::Link),
            entries => entries.map_err(|_| Obstacle::Unreadable)?,
        };
        built |= !folder.is_empty() && entries.iter().any(|e| e.name == "CACHEDIR.TAG");
        let here = join(&folder, name);
        let Some(entry) = entries.iter().find(|entry| entry.name == *name) else {
            let lower = name.to_lowercase();
            if let Some(other) = entries.iter().find(|e| e.name.to_lowercase() == lower) {
                let mut there = join(&folder, &other.name);
                if !last {
                    there = join(&there, &parts[i + 1..].join("/"));
                }
                return Err(Obstacle::Spelling(there));
            }
            return Ok((Found::Nothing, built));
        };
        if entry.blocked {
            return Err(Obstacle::Link);
        }
        if entry.private {
            return Err(Obstacle::Private);
        }
        if last {
            let found = if entry.directory {
                Found::Folder
            } else {
                Found::File
            };
            return Ok((found, built));
        }
        if !entry.directory {
            return Err(Obstacle::InTheWay(here));
        }
        folder = here;
    }
    Ok((Found::Folder, built))
}

/// What the project has under a name, and whether it can be executed. `None` when there is
/// nothing. The error is one sentence for the person.
pub(crate) type Now = Result<Option<(Vec<u8>, bool)>, String>;

/// What it has under exactly this name now.
pub(crate) fn now_in(project: &dyn Project, path: &str) -> Now {
    let found = look(project, path);
    now(found, || project.read_tracked(path, FILE_BYTES))
}

/// As [`now_in`], for a file that a result went into. Git may leave it out since, and then its
/// name can make it private. So this is only for taking the result out again, never for showing
/// what is in it.
pub(crate) fn now_in_applied(project: &dyn Project, path: &str) -> Now {
    let found = match look(project, path) {
        Err(Obstacle::Private) if !private_project_path(path) => Ok((Found::File, false)),
        found => found,
    };
    now(found, || project.reader().read_private(path, FILE_BYTES))
}

fn now(
    found: Result<(Found, bool), Obstacle>,
    read: impl FnOnce() -> io::Result<(Vec<u8>, Option<bool>)>,
) -> Now {
    match found {
        Ok((Found::File, _)) => {}
        Ok((Found::Nothing, _)) => return Ok(None),
        Ok((Found::Folder, _)) => return Err("There is a folder with this name now.".into()),
        Err(obstacle) => return Err(obstacle.sentence()),
    }
    match read() {
        Ok((data, executable)) => Ok(Some((data, executable.unwrap_or(false)))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) if e.kind() == ErrorKind::FileTooLarge => {
            Err("It is too large to compare now.".into())
        }
        Err(e) if e.kind() == ErrorKind::PermissionDenied => Err(Obstacle::Link.sentence()),
        Err(_) => Err(Obstacle::Unreadable.sentence()),
    }
}

/// A file as the agent sees it.
pub(crate) struct Current {
    pub data: Vec<u8>,
    pub side: Side,
    /// The project's own version, not one the agent made.
    pub in_project: bool,
}

fn in_project(project: &dyn Project, path: &str) -> Tried<Option<Current>> {
    let (data, executable) = match project.read_tracked(path, FILE_BYTES) {
        Ok(read) => read,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) if e.kind() == ErrorKind::FileTooLarge => {
            return Err(No::new(
                path,
                "Asked for a file that is too large for an agent.",
                format!(
                    "This file is larger than {} KiB. Work without it.",
                    FILE_BYTES >> 10
                ),
            )
            .leaving_out(LeftOutWhy::TooLarge)
            .into());
        }
        Err(e) if e.kind() == ErrorKind::PermissionDenied => return Err(No::link(path).into()),
        Err(_) => return Err(No::unreadable(path).into()),
    };
    if std::str::from_utf8(&data).is_ok_and(names::holds_a_key) {
        return Err(No::private(path).leaving_out(LeftOutWhy::HoldsKey).into());
    }
    Ok(Some(Current {
        side: Side::of(&data, executable.unwrap_or(false)),
        data,
        in_project: true,
    }))
}

/// What a change does to the stored copy.
pub(crate) struct Changed {
    pub path: String,
    /// How many files differ from the project after this.
    pub count: usize,
    /// `None` when the file is again as the agent found it.
    pub change: Option<Change>,
    /// The agent had not changed this file before.
    pub first: bool,
    pub was: Option<Vec<u8>>,
    pub now: Option<Vec<u8>>,
}

#[derive(Clone)]
pub(crate) struct Copy<'a> {
    pub project: &'a dyn Project,
    pub store: &'a Store,
    pub run: &'a RunId,
    pub may: &'a MayChange,
    /// What the person named, and so gave to the agent even if Git ignores it.
    pub named: Vec<String>,
    pub changes: BTreeMap<String, Change>,
}

impl<'a> Copy<'a> {
    pub fn open(
        project: &'a dyn Project,
        store: &'a Store,
        run: &'a RunId,
        may: &'a MayChange,
        about: Option<&RunAbout>,
    ) -> crate::Result<Self> {
        Ok(Self {
            project,
            store,
            run,
            may,
            named: given::named(about, may),
            changes: store.changes(run)?,
        })
    }

    fn look(&self, path: &str) -> Tried<(Found, bool)> {
        Ok(look(self.project, path).map_err(|obstacle| obstacle.no(path))?)
    }

    /// What the project's ignore rules leave out isn't in the copy.
    fn unless_ignored(&self, path: &str, directory: bool) -> Tried<()> {
        let slash = if directory { "/" } else { "" };
        match is_left_out(self.project, &self.named, path, directory) {
            Ok(false) => Ok(()),
            Ok(true) => Err(No::ignored(&format!("{path}{slash}")).into()),
            Err(Unknown) => Err(No::unknown(path).into()),
        }
    }

    fn holds_added(&self, folder: &str) -> bool {
        self.changes
            .iter()
            .any(|(path, change)| change.agent != Side::Missing && below(folder, path))
    }

    /// Whether this folder is there in the copy.
    pub fn folder(&self, path: &str) -> Tried<()> {
        if path.is_empty() || self.holds_added(path) {
            return Ok(());
        }
        match self.look(path)?.0 {
            Found::Folder => self.unless_ignored(path, true),
            Found::File => Err(No::new(
                path,
                "Asked for a file as if it were a folder.",
                "This is a file. Use read_file to read it.",
            )
            .into()),
            Found::Nothing => Err(No::new(
                path,
                "Looked for a folder that isn't there.",
                "There is no such folder. Use list_files to see what there is.",
            )
            .into()),
        }
    }

    /// The names in one folder as the agent sees them. The project's own private, unsafe
    /// and ignored entries are only counted.
    pub fn list(&self, folder: &str) -> Tried<(BTreeMap<String, bool>, usize)> {
        self.folder(folder)?;
        let unknown = |Unknown| No::unknown(folder);
        let mut ignored = Ignored::new(self.project, &self.named).map_err(unknown)?;
        let mut reader = self.project.reader();
        let (around, entries) = ignored.go_to(&mut reader, folder).map_err(unknown)?;
        let mut names = BTreeMap::new();
        let mut left_out = 0;
        for entry in entries {
            let path = join(folder, &entry.name);
            if entry.blocked || entry.private || ignored.leaves_out(around, &path, entry.directory)
            {
                left_out += 1;
            } else if self
                .changes
                .get(&path)
                .is_none_or(|c| c.agent != Side::Missing)
            {
                names.insert(entry.name, entry.directory);
            }
        }
        for (path, change) in &self.changes {
            if change.agent != Side::Missing && below(folder, path) {
                let rest = path[folder.len()..].trim_start_matches('/');
                match rest.split_once('/') {
                    Some((name, _)) => names.insert(name.into(), true),
                    None => names.insert(rest.into(), false),
                };
            }
        }
        Ok((names, left_out))
    }

    /// `None` when there is no such file in the copy.
    pub fn current(&self, path: &str) -> Tried<Option<Current>> {
        if let Some(change) = self.changes.get(path) {
            if change.agent == Side::Missing {
                return Ok(None);
            }
            return Ok(Some(Current {
                data: self.store.text(self.run, path, false)?,
                side: change.agent.clone(),
                in_project: false,
            }));
        }
        if self.holds_added(path) {
            return Err(No::folder(path).into());
        }
        match self.look(path)?.0 {
            Found::Folder => Err(No::folder(path).into()),
            Found::Nothing => Ok(None),
            Found::File => {
                self.unless_ignored(path, false)?;
                in_project(self.project, path)
            }
        }
    }

    /// Whether its text comes from the project, at least in part.
    pub fn is_from_project(&self, path: &str) -> bool {
        let change = self.changes.get(path);
        change.is_none_or(|change| change.start != Side::Missing)
    }

    /// As [`current`](Self::current), for something that has to be there and be text.
    pub fn text(&self, path: &str) -> Tried<(Current, Text)> {
        let Some(current) = self.current(path)? else {
            let gone = self.changes.contains_key(path);
            return Err(No::new(
                path,
                "Asked for a file that isn't there.",
                if gone {
                    "You deleted this file."
                } else {
                    "There is no such file. Use list_files or search to find it."
                },
            )
            .into());
        };
        let Some(text) = Text::of(&current.data) else {
            return Err(No::new(
                path,
                "Asked for a file that isn't text.",
                "This file isn't text, so it can't be read or edited here.",
            )
            .leaving_out(LeftOutWhy::NotText)
            .into());
        };
        Ok((current, text))
    }

    /// An agent that replaces or deletes a file has to know what is in it now. Otherwise
    /// something the person wrote a minute ago would be gone without anyone noticing.
    fn knows(&self, path: &str, current: &Current, mark: &Mark) -> Tried<()> {
        if mark.knows == Some(digest_of_text(&current.data)) {
            return Ok(());
        }
        let was_known = mark.knows.is_some() && current.in_project;
        Err(if was_known {
            No::new(
                path,
                "Wanted to change a file that was changed in the project after it read it.",
                "This file has changed since you read it. Read it again before you change it.",
            )
        } else {
            No::new(
                path,
                "Wanted to replace or delete a file it hadn't read to the end.",
                "Read this file from the first line to the last before you replace or delete it.",
            )
        }
        .into())
    }

    /// The file as a whole becomes `text`, or a new file appears.
    pub fn write(&self, path: &str, text: &str, mark: &Mark) -> Tried<Changed> {
        self.may_change(path)?;
        let plain = text.replace("\r\n", "\n");
        let Some(current) = self.current(path)? else {
            self.room_for(path)?;
            return self.change(path, None, Some(plain.into_bytes()));
        };
        let Some(before) = Text::of(&current.data) else {
            return Err(No::new(
                path,
                "Wanted to write text into a file that isn't text.",
                "This file isn't text. Leave it as it is.",
            )
            .into());
        };
        self.knows(path, &current, mark)?;
        let plain = ended_as(&before.plain, plain);
        let data = before.rewritten(&current.data, &plain);
        self.change(path, Some(current), Some(data))
    }

    /// Replaces the only place where `old` is found. Its basis is the file as it is now,
    /// so nothing the person wrote gets lost.
    pub fn edit(&self, path: &str, old: &str, new: &str) -> Tried<Changed> {
        self.may_change(path)?;
        let (current, text) = self.text(path)?;
        let old = old.replace("\r\n", "\n");
        let new = new.replace("\r\n", "\n");
        let place = text.plain.find(&old).filter(|_| !old.is_empty());
        let Some(at) = place else {
            return Err(No::new(
                path,
                "Wanted to change lines that aren't in this file.",
                "The old text isn't in this file. Copy it exactly, with its spaces and line \
                 breaks. If the file changed, read it again.",
            )
            .into());
        };
        if text.plain.rfind(&old) != Some(at) {
            return Err(No::new(
                path,
                "Wanted to change lines that are in this file more than once.",
                "The old text is in this file more than once. Add lines around it until it \
                 is found only once.",
            )
            .into());
        }
        let original = &current.data[if text.bom { BOM.len() } else { 0 }..];
        let from = original_offset(original, at);
        let to = original_offset(original, at + old.len());
        let mut data = Vec::with_capacity(current.data.len() + new.len());
        if text.bom {
            data.extend(BOM);
        }
        data.extend(&original[..from]);
        data.extend(text.styled(&new));
        data.extend(&original[to..]);
        self.change(path, Some(current), Some(data))
    }

    pub fn delete(&self, path: &str, mark: &Mark) -> Tried<Changed> {
        self.may_change(path)?;
        let Some(current) = self.current(path)? else {
            return Err(No::new(
                path,
                "Wanted to delete a file that isn't there.",
                "There is no such file.",
            )
            .into());
        };
        // It can't know what is in a picture, and has no way to find out.
        if Text::of(&current.data).is_some() {
            self.knows(path, &current, mark)?;
        }
        self.change(path, Some(current), None)
    }

    /// What the person lets it change. And a change to what tools create would be lost with
    /// the next install or build.
    fn may_change(&self, path: &str) -> Tried<()> {
        if let Some(no) = may::no(self.may, path) {
            // What it couldn't even read is nothing to ask the person for.
            self.current(path)?;
            return Err(no.into());
        }
        if self.changes.contains_key(path) || !self.look(path)?.1 {
            return Ok(());
        }
        Err(No::new(
            path,
            "Wanted to change something that tools create again and again.",
            "Tools fill this folder and would replace your change. Change the source instead.",
        )
        .into())
    }

    /// Whether a new file may appear at a path where nothing is.
    fn room_for(&self, path: &str) -> Tried<()> {
        let bad = |c: char| matches!(c, '<' | '>' | '"' | '|' | '?' | '*');
        if path.chars().any(bad) {
            return Err(No::new(
                path,
                "Wanted to use a name that doesn't work on every computer.",
                "Names with < > \" | ? or * don't work on every computer. Choose another one.",
            )
            .into());
        }
        // A name the project has in another spelling was already refused by `look`.
        if self.changes.contains_key(path) {
            return Ok(());
        }
        let lower = path.to_lowercase();
        for (other, change) in &self.changes {
            if change.agent == Side::Missing {
                continue;
            }
            let lower_other = other.to_lowercase();
            if below(&lower_other, &lower) {
                return Err(No::in_the_way(path, other).into());
            }
            let shared = other
                .split('/')
                .zip(path.split('/'))
                .take_while(|(a, b)| a.to_lowercase() == b.to_lowercase());
            for (there, asked) in shared {
                if there != asked {
                    return Err(No::other_case(path, other).into());
                }
            }
        }
        Ok(())
    }

    fn change(
        &self,
        path: &str,
        current: Option<Current>,
        data: Option<Vec<u8>>,
    ) -> Tried<Changed> {
        if data.as_ref().is_some_and(|data| data.len() > FILE_BYTES) {
            return Err(No::new(
                path,
                "Wanted to write a file that is too large.",
                format!(
                    "A file can have at most {} KiB. Split it up.",
                    FILE_BYTES >> 10
                ),
            )
            .into());
        }
        let text = |data| std::str::from_utf8(data).unwrap_or_default();
        let before = current.as_ref().map_or("", |c| text(&c.data));
        let unseen = data.as_deref().and_then(|data| added(before, text(data)));
        if let Some(Unseen { line, char, .. }) = unseen {
            return Err(No::new(
                path,
                "Wanted to write a character that nobody can see.",
                format!(
                    "Line {line} of the file would have U+{:04X} in it, which nobody can see. \
                     Write it as an escape, or leave it out.",
                    u32::from(char)
                ),
            )
            .into());
        }
        let executable = matches!(
            current.as_ref().map(|c| &c.side),
            Some(Side::File {
                executable: true,
                ..
            })
        );
        let agent = data
            .as_deref()
            .map_or(Side::Missing, |data| Side::of(data, executable));
        let known = self.changes.get(path);
        let was = current.as_ref().map_or(&Side::Missing, |c| &c.side);
        if agent.same(was) {
            return Err(No::new(
                path,
                "Wrote a file exactly as it already was.",
                "The file already is exactly like this.",
            )
            .into());
        }
        let start = known.map_or(was, |known| &known.start).clone();
        let first = known.is_none();
        let was = current.map(|current| current.data);
        if agent.same(&start) {
            return Ok(Changed {
                path: path.into(),
                count: self.changes.len() - usize::from(!first),
                change: None,
                first,
                was,
                now: data,
            });
        }
        let others = self.changes.iter().filter(|(other, _)| *other != path);
        let (count, bytes) = others.fold((1, start.bytes() + agent.bytes()), |(n, sum), (_, c)| {
            (n + 1, sum + c.start.bytes() + c.agent.bytes())
        });
        if count > CHANGED_FILES || bytes > CHANGED_BYTES {
            return Err(No::new(
                path,
                "Reached the limit of what one run can change.",
                format!(
                    "One run can change at most {CHANGED_FILES} files and {} MiB. Finish with \
                     what you have and say what is left.",
                    CHANGED_BYTES >> 20
                ),
            )
            .into());
        }
        Ok(Changed {
            path: path.into(),
            count,
            change: Some(Change { start, agent }),
            first,
            was,
            now: data,
        })
    }
}

const BOM: &[u8] = "\u{feff}".as_bytes();

/// How a file looks to the agent, and what it needs to look like itself again.
pub(crate) struct Text {
    /// With plain line breaks and without a byte order mark.
    pub plain: String,
    bom: bool,
    crlf: bool,
}

impl Text {
    pub fn of(data: &[u8]) -> Option<Self> {
        let bom = data.starts_with(BOM);
        let text = std::str::from_utf8(&data[if bom { BOM.len() } else { 0 }..]).ok()?;
        if text.contains('\0') {
            return None;
        }
        let breaks = text.matches('\n').count();
        let crlf = text.matches("\r\n").count();
        Some(Self {
            plain: text.replace("\r\n", "\n"),
            bom,
            crlf: crlf * 2 > breaks,
        })
    }

    /// Plain text in the style of this file.
    fn styled(&self, plain: &str) -> Vec<u8> {
        match self.crlf {
            true => plain.replace('\n', "\r\n").into(),
            false => plain.into(),
        }
    }

    /// The whole file, which was `data`, with this plain text. Lines that stay end as they
    /// did, also in a file where some end differently.
    fn rewritten(&self, data: &[u8], plain: &str) -> Vec<u8> {
        let mut whole = Vec::with_capacity(data.len() + plain.len());
        if self.bom {
            whole.extend(BOM);
        }
        let Ok(diff) = line_diff(&self.plain, plain) else {
            whole.extend(self.styled(plain));
            return whole;
        };
        let original = data[whole.len()..].split_inclusive(|byte| *byte == b'\n');
        let original: Vec<&[u8]> = original.collect();
        let lines: Vec<&str> = plain.split_inclusive('\n').collect();
        let mut at = 0;
        for edit in diff.hunks() {
            whole.extend(original[at..edit.before.start as usize].concat());
            for line in &lines[edit.after.start as usize..edit.after.end as usize] {
                whole.extend(self.styled(line));
            }
            at = edit.before.end as usize;
        }
        whole.extend(original[at..].concat());
        whole
    }
}

/// Models forget the line break at the end of a file, or add one. A file that is written
/// anew ends as it did.
fn ended_as(before: &str, mut text: String) -> String {
    match (before.ends_with('\n'), text.ends_with('\n')) {
        _ if before.is_empty() || text.is_empty() => {}
        (true, false) => text.push('\n'),
        (false, true) => {
            text.pop();
        }
        _ => {}
    }
    text
}

/// Where a position in the plain text is in the file itself, whose lines may end differently.
fn original_offset(original: &[u8], plain: usize) -> usize {
    let mut at = 0;
    for _ in 0..plain {
        if original[at..].starts_with(b"\r\n") {
            at += 1;
        }
        at += 1;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_leaves_every_other_byte_as_it_was() {
        let file = "\u{feff}one\r\ntwo\nthree\r\nfour\r\n".as_bytes();
        let text = Text::of(file).unwrap();
        assert_eq!(text.plain, "one\ntwo\nthree\nfour\n");
        let original = &file[BOM.len()..];
        let at = text.plain.find("three\n").unwrap();
        let from = original_offset(original, at);
        let to = original_offset(original, at + "three\n".len());
        assert_eq!(&original[from..to], b"three\r\n");
        assert_eq!(text.styled("a\nb\n"), b"a\r\nb\r\n");

        let whole = text.rewritten(file, "zero\none\ntwo\nthird\nfour\n");
        let expected = "\u{feff}zero\r\none\r\ntwo\nthird\r\nfour\r\n";
        assert_eq!(whole, expected.as_bytes());
        assert_eq!(text.rewritten(file, &text.plain), file);
    }

    #[test]
    fn a_path_can_only_mean_something_inside_the_copy() {
        let refused = |asked: &str| match path_of(asked) {
            Err(Trouble::No(no)) => no,
            _ => panic!("{asked}"),
        };
        for asked in [
            "",
            "/etc/passwd",
            "../other",
            "src/../../other",
            "C:/Windows/win.ini",
            "src\\main.rs",
            "file:///etc/passwd",
            "src/main.rs:stream",
            "~/.bashrc",
            "a/\u{202e}txt.exe",
            "a/.g\u{200c}it/config",
            "NUL",
        ] {
            assert_eq!(refused(asked).said.as_deref(), Some(asked));
        }
        for asked in [".git/config", ".GIT/hooks/pre-commit", "a\\.git\\config"] {
            assert!(refused(asked).step.contains("repository"), "{asked}");
        }
        assert_eq!(refused(".env").left_out, Some(LeftOutWhy::Private));
        assert!(path_of("./src/main.rs").is_ok_and(|path| path == "src/main.rs"));
        for top in ["", ".", "./"] {
            assert!(folder_of(top).is_ok_and(|path| path.is_empty()), "{top}");
        }
        assert!(folder_of("src/").is_ok_and(|path| path == "src"));
        assert!(folder_of("/").is_err());
        assert!(folder_of("src/secrets/").is_ok_and(|path| path == "src/secrets"));
        assert!(folder_of("home/.ssh").is_err());
    }
}
