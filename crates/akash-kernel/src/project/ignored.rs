//! What Git is told to leave out. Asked only where a name leaves a doubt.

use std::{
    io::{self, ErrorKind},
    path::Path,
};

use gix_glob::pattern::Case;

use super::{Project, ProjectReader, join};

const RULES_BYTES: usize = 256 << 10;

/// The rules that count in one folder.
#[derive(Default)]
pub(super) struct Rules {
    /// The person's for all repositories, the one this repository keeps for itself, then one for
    /// each of `folders`.
    lists: gix_ignore::Search,
    /// From the top of the project down.
    folders: Vec<String>,
}

impl ProjectReader<'_> {
    /// As `git check-ignore`. Git doesn't tell upper from lower case on Windows, so that is never
    /// done here.
    pub(super) fn is_left_out(&mut self, path: &str) -> io::Result<bool> {
        if self.rules.lists.patterns.is_empty() {
            // Not seeing one of these doesn't make source code private.
            let persons = self.project.git_excludes(RULES_BYTES);
            let own = self.project.git_file("info/exclude", RULES_BYTES);
            for rules in [persons, own] {
                let (rules, lists) = (rules.unwrap_or_default(), &mut self.rules.lists);
                lists.add_patterns_buffer(&rules, "exclude", None, Default::default())?;
            }
        }
        let slashes = path.match_indices('/').map(|(at, _)| at);
        let mut folder = "";
        for (depth, end) in slashes.chain([path.len()]).enumerate() {
            if self.rules.folders.get(depth).map(String::as_str) != Some(folder) {
                self.rules.folders.truncate(depth);
                self.rules.lists.patterns.truncate(depth + 2);
                let name = join(folder, ".gitignore");
                let rules = match self.read_private(&name, RULES_BYTES) {
                    Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
                    read => read?.0,
                };
                let lists = &mut self.rules.lists;
                let top = Some(Path::new(""));
                lists.add_patterns_buffer(&rules, name, top, Default::default())?;
                self.rules.folders.push(folder.into());
            }
            folder = &path[..end];
            let found = self.rules.lists.pattern_matching_relative_path(
                folder.into(),
                Some(end < path.len()),
                Case::Fold,
            );
            // Whatever lies in such a folder is left out with it.
            if found.is_some_and(|found| !found.pattern.is_negative()) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
