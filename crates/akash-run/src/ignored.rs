//! What the project's ignore rules leave out, read the way Git reads them.
//!
//! No agent gets any of it, because people keep their own settings and passwords in files that
//! are never committed. Only the person can hand one over, by naming it.

use std::{collections::BTreeSet, io::ErrorKind, path::Path};

use akash_kernel::{Entry, Project, ProjectReader};
use gix_glob::pattern::Case;

use crate::copy::{Found, join, look};

#[cfg(test)]
mod tests;

const BYTES: usize = 256 << 10;

/// There are rules that can't be read, so nobody can tell what they leave out.
pub(crate) struct Unknown;

pub(crate) struct Ignored<'a> {
    rules: gix_ignore::Search,
    case: Case,
    /// Let in although a rule covers it. What is in a named folder is let in with it, unless
    /// a rule covers that as well.
    named: &'a [String],
}

impl<'a> Ignored<'a> {
    pub fn new(project: &dyn Project, named: &'a [String]) -> Result<Self, Unknown> {
        let repositorys = match project.git_file("info/exclude", BYTES) {
            Ok(bytes) => Some(bytes),
            // `Unsupported`: a worktree whose repository AkashOS wasn't given.
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::Unsupported) => None,
            Err(_) => return Err(Unknown),
        };
        let mut rules = gix_ignore::Search::default();
        // What comes later has the last word.
        for bytes in [persons_list(project), repositorys].iter().flatten() {
            rules
                .add_patterns_buffer(bytes, "exclude", None, Default::default())
                .map_err(|_| Unknown)?;
        }
        Ok(Self {
            rules,
            case: Case::Fold,
            named,
        })
    }

    /// Takes in the rules that stand in this folder. They count until [`leave`](Self::leave).
    /// The first folder is the top one.
    pub fn enter(
        &mut self,
        reader: &mut ProjectReader,
        folder: &str,
        entries: &[Entry],
    ) -> Result<(), Unknown> {
        if folder.is_empty() {
            self.case = case_in(reader, entries);
        }
        let mut own = entries
            .iter()
            .filter(|entry| entry.name.eq_ignore_ascii_case(".gitignore"));
        // Git follows no link to its rules either.
        if own.all(|entry| entry.directory || entry.link) {
            return Ok(());
        }
        let path = join(folder, ".gitignore");
        let bytes = match reader.read_tracked(&path, BYTES) {
            Ok((bytes, _)) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(Unknown),
        };
        let root = Path::new("project");
        self.rules
            .add_patterns_buffer(&bytes, root.join(path), Some(root), Default::default())
            .map_err(|_| Unknown)
    }

    pub fn depth(&self) -> usize {
        self.rules.patterns.len()
    }

    /// Forgets the rules of every folder entered since `depth`.
    pub fn leave(&mut self, depth: usize) {
        self.rules.patterns.truncate(depth);
    }

    /// Takes in all rules on the way down to this folder, and its own. Answers whether they
    /// leave the folder out, and what the project has in it.
    pub fn go_to(
        &mut self,
        reader: &mut ProjectReader,
        folder: &str,
    ) -> Result<(bool, Vec<Entry>), Unknown> {
        let on_the_way = folder.match_indices('/').map(|(at, _)| &folder[..at]);
        let itself = Some(folder).filter(|folder| !folder.is_empty());
        let (mut left_out, mut entries) = (false, Vec::new());
        for part in [""].into_iter().chain(on_the_way).chain(itself) {
            left_out = !part.is_empty() && self.leaves_out(left_out, part, true);
            entries = match reader.scan(part) {
                Ok(entries) => entries,
                // Only the agent has this folder.
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok((left_out, Vec::new())),
                Err(_) => return Err(Unknown),
            };
            self.enter(reader, part, &entries)?;
        }
        Ok((left_out, entries))
    }

    /// Whether a rule leaves this out, or the folder `around` it is left out: no rule can take
    /// anything in there back in.
    pub fn leaves_out(&self, around: bool, path: &str, directory: bool) -> bool {
        if is_among(self.named, path) {
            return false;
        }
        let rules = &self.rules;
        let found = rules.pattern_matching_relative_path(path.into(), Some(directory), self.case);
        around || found.is_some_and(|found| !found.pattern.is_negative())
    }
}

/// What the person has Git ignore in every repository. `None` when AkashOS can't see it.
pub(crate) fn persons_list(project: &dyn Project) -> Option<Vec<u8>> {
    project.git_excludes(BYTES).ok()
}

/// As [`Ignored::leaves_out`], for a single path.
pub(crate) fn is_left_out(
    project: &dyn Project,
    named: &[String],
    path: &str,
    directory: bool,
) -> Result<bool, Unknown> {
    if is_among(named, path) {
        return Ok(false);
    }
    let mut ignored = Ignored::new(project, named)?;
    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let (around, _) = ignored.go_to(&mut project.reader(), folder)?;
    Ok(ignored.leaves_out(around, path, directory))
}

fn is_among(named: &[String], path: &str) -> bool {
    let mut named = named.iter().map(|named| named.trim_end_matches('/'));
    named.any(|named| named == path)
}

/// Those that an agent only gets because the person named them. A folder ends with a slash.
pub(crate) fn given_anyway(project: &dyn Project, named: &[String]) -> Vec<String> {
    let given = |path: &String| {
        let path = path.trim_end_matches('/');
        let (directory, slash) = match look(project, path) {
            Ok((Found::Folder, _)) => (true, "/"),
            Ok((Found::File, _)) => (false, ""),
            Ok((Found::Nothing, _)) | Err(_) => return None,
        };
        let left_out = is_left_out(project, &[], path, directory).unwrap_or_default();
        left_out.then(|| format!("{path}{slash}"))
    };
    let given: BTreeSet<String> = named.iter().filter_map(given).collect();
    given.into_iter().collect()
}

/// Git pays no attention to upper and lower case where the filesystem doesn't either.
fn case_in(reader: &mut ProjectReader, entries: &[Entry]) -> Case {
    let other = |name: &str| match name.to_ascii_uppercase() {
        upper if upper == name => name.to_ascii_lowercase(),
        upper => upper,
    };
    let to_try = entries.iter().find(|entry| {
        !(entry.directory || entry.blocked || entry.private) && other(&entry.name) != entry.name
    });
    // Without a file to try it on, leaving out too much is the better mistake.
    let Some(file) = to_try else {
        return Case::Fold;
    };
    let other = other(&file.name);
    if entries.iter().any(|entry| entry.name == other) {
        return Case::Sensitive;
    }
    match reader.read_tracked(&other, 0) {
        Err(e) if e.kind() == ErrorKind::NotFound => Case::Sensitive,
        _ => Case::Fold,
    }
}
