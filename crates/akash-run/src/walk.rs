//! One walk over everything an agent may see, and what it doesn't get to see.

use std::{
    ops::ControlFlow,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use akash_kernel::{Entry, Project, ProjectReader};
use akash_proto::LeftOutWhy;
use bstr::ByteSlice;
use gix_glob::pattern::Case;

use crate::{
    copy::{below, join},
    names,
};

const ENTRIES: usize = 100_000;
const RULES_BYTES: usize = 256 << 10;

pub(crate) enum Seen<'a> {
    File(&'a str),
    /// A folder ends with a slash, and nothing in it was looked at.
    LeftOut(&'a str, LeftOutWhy),
}

/// Goes through the project below `under`, without what its ignore rules leave out.
/// Answers `false` when it stopped before the end, because of `visit`, `stop` or its limit.
///
/// The code search for the person has a walk of its own in `akash-live`. That one doesn't
/// need to say what it skipped, and shows private names to the person.
pub(crate) fn walk(
    project: &dyn Project,
    under: &str,
    stop: &AtomicBool,
    visit: &mut dyn FnMut(Seen) -> ControlFlow<()>,
) -> bool {
    let mut rules = gix_ignore::Search::default();
    if let Ok(bytes) = project.git_file("info/exclude", RULES_BYTES) {
        let _ = rules.add_patterns_buffer(&bytes, "info/exclude", None, Default::default());
    }
    let mut walk = Walk {
        reader: project.reader(),
        under,
        stop,
        rules,
        entries: 0,
        visit,
    };
    walk.folder("").is_continue()
}

struct Walk<'a> {
    reader: ProjectReader<'a>,
    under: &'a str,
    stop: &'a AtomicBool,
    rules: gix_ignore::Search,
    entries: usize,
    visit: &'a mut dyn FnMut(Seen) -> ControlFlow<()>,
}

impl Walk<'_> {
    fn folder(&mut self, folder: &str) -> ControlFlow<()> {
        // It may have gone since its parent was read.
        let Ok(entries) = self.reader.scan(folder) else {
            return ControlFlow::Continue(());
        };
        // Build output, also where no rule says so.
        let cache = entries.iter().any(|entry| entry.name == "CACHEDIR.TAG");
        if cache && !folder.is_empty() && !(folder == self.under || below(folder, self.under)) {
            return ControlFlow::Continue(());
        }
        let before = self.rules.patterns.len();
        let has_rules =
            |entry: &Entry| entry.name == ".gitignore" && !entry.directory && !entry.blocked;
        if entries.iter().any(has_rules) {
            self.add_rules(&join(folder, ".gitignore"));
        }
        for entry in &entries {
            self.entries += 1;
            if self.entries > ENTRIES || self.stop.load(Ordering::Relaxed) {
                return ControlFlow::Break(());
            }
            let path = join(folder, &entry.name);
            let on_the_way = entry.directory && (path == self.under || below(&path, self.under));
            let inside = below(self.under, &path);
            if !on_the_way && !inside {
                continue;
            }
            let why = if entry.name.eq_ignore_ascii_case(".git") {
                Some(LeftOutWhy::Git)
            } else if entry.blocked {
                Some(LeftOutWhy::Unsafe)
            } else if entry.private || names::private(&path) {
                Some(LeftOutWhy::Private)
            } else {
                None
            };
            if let Some(why) = why {
                let shown = if entry.directory {
                    format!("{path}/")
                } else {
                    path
                };
                (self.visit)(Seen::LeftOut(&shown, why))?;
            } else if on_the_way {
                // Asked for by name, so it counts even if it is ignored.
                self.folder(&path)?;
            } else if !self.ignored(&path, entry.directory) {
                if entry.directory {
                    self.folder(&path)?;
                } else {
                    (self.visit)(Seen::File(&path))?;
                }
            }
        }
        self.rules.patterns.truncate(before);
        ControlFlow::Continue(())
    }

    fn add_rules(&mut self, path: &str) {
        let Ok((bytes, _)) = self.reader.read_tracked(path, RULES_BYTES) else {
            return;
        };
        let root = Path::new("project");
        let _ =
            self.rules
                .add_patterns_buffer(&bytes, root.join(path), Some(root), Default::default());
    }

    fn ignored(&self, path: &str, directory: bool) -> bool {
        self.rules
            .pattern_matching_relative_path(
                path.as_bytes().as_bstr(),
                Some(directory),
                Case::Sensitive,
            )
            .is_some_and(|found| !found.pattern.is_negative())
    }
}
