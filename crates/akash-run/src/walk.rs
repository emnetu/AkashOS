//! One walk over everything an agent may see, and what it doesn't get to see.

use std::{
    ops::ControlFlow,
    sync::atomic::{AtomicBool, Ordering},
};

use akash_kernel::{Entry, Project, ProjectReader};
use akash_proto::LeftOutWhy;

use crate::{
    copy::{below, join},
    ignored::{Ignored, Unknown},
    names,
};

const ENTRIES: usize = 100_000;

pub(crate) enum Seen<'a> {
    File(&'a str),
    /// A folder ends with a slash, and nothing in it was looked at.
    LeftOut(&'a str, LeftOutWhy),
}

/// Goes through the project below `under`. Its ignore rules leave out whatever isn't `named`.
/// Answers `false` when it stopped before the end, because of `visit`, `stop` or its limit.
///
/// The code search for the person has a walk of its own in `akash-live`. That one doesn't
/// need to say what it skipped, and shows private names to the person.
pub(crate) fn walk(
    project: &dyn Project,
    named: &[String],
    under: &str,
    stop: &AtomicBool,
    visit: &mut dyn FnMut(Seen) -> ControlFlow<()>,
) -> Result<bool, Unknown> {
    let mut walk = Walk {
        reader: project.reader(),
        under,
        stop,
        ignored: Ignored::new(project, named)?,
        entries: 0,
        visit,
    };
    Ok(walk.folder("")?.is_continue())
}

struct Walk<'a> {
    reader: ProjectReader<'a>,
    under: &'a str,
    stop: &'a AtomicBool,
    ignored: Ignored<'a>,
    entries: usize,
    visit: &'a mut dyn FnMut(Seen) -> ControlFlow<()>,
}

impl Walk<'_> {
    fn folder(&mut self, folder: &str) -> Result<ControlFlow<()>, Unknown> {
        // It may have gone since its parent was read.
        let Ok(entries) = self.reader.scan(folder) else {
            return Ok(ControlFlow::Continue(()));
        };
        // Build output, also where no rule says so.
        let cache = entries.iter().any(|entry| entry.name == "CACHEDIR.TAG");
        if cache && !folder.is_empty() && !(folder == self.under || below(folder, self.under)) {
            return Ok(ControlFlow::Continue(()));
        }
        let depth = self.ignored.depth();
        self.ignored.enter(&mut self.reader, folder, &entries)?;
        for entry in &entries {
            self.entries += 1;
            if self.entries > ENTRIES || self.stop.load(Ordering::Relaxed) {
                return Ok(ControlFlow::Break(()));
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
            } else if self.ignored.leaves_out(false, &path, entry.directory) {
                Some(LeftOutWhy::Ignored)
            } else {
                None
            };
            let flow = match why {
                Some(why) => self.leave_out(&path, entry, why),
                None if entry.directory => match self.folder(&path) {
                    // Nobody can tell what in there no agent gets.
                    Err(Unknown) => self.leave_out(&path, entry, LeftOutWhy::Unsafe),
                    Ok(flow) => flow,
                },
                None => (self.visit)(Seen::File(&path)),
            };
            if flow.is_break() {
                return Ok(flow);
            }
        }
        self.ignored.leave(depth);
        Ok(ControlFlow::Continue(()))
    }

    fn leave_out(&mut self, path: &str, entry: &Entry, why: LeftOutWhy) -> ControlFlow<()> {
        let slash = if entry.directory { "/" } else { "" };
        (self.visit)(Seen::LeftOut(&format!("{path}{slash}"), why))
    }
}
