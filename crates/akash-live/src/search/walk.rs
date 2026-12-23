//! A resumable depth-first walk. Ignore rules are scoped to the directory
//! that supplied them. Nothing here asks Git or the OS to discover parents.

use std::{io::ErrorKind, path::Path, vec::IntoIter};

use akash_kernel::{Entry, Project, ProjectReader};
use gix_object::bstr::ByteSlice;

use crate::{Error, Result};

const RULE_FILE: usize = 64 * 1024;

pub(crate) struct Walk {
    stack: Vec<Directory>,
    ignore: Option<gix_ignore::Search>,
    rules: usize,
    entries: usize,
    names: usize,
    pub partial: bool,
}

struct Directory {
    path: String,
    entries: IntoIter<Entry>,
    before: usize,
}

pub(crate) enum Step {
    File { path: String, private: bool },
    Continue,
    Done,
}

impl Walk {
    pub fn start(project: &dyn Project, include_ignored: bool, entries: usize) -> Result<Self> {
        let mut walk = Self {
            stack: Vec::new(),
            ignore: (!include_ignored).then(gix_ignore::Search::default),
            rules: 1024 * 1024,
            entries,
            names: 8 << 20,
            partial: false,
        };
        if let Some(ignore) = &mut walk.ignore {
            match project.git_file("info/exclude", RULE_FILE) {
                Ok(bytes) => {
                    ignore.add_patterns_buffer(&bytes, "info/exclude", None, Default::default())?;
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::Unsupported
                    ) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::PermissionDenied | ErrorKind::FileTooLarge
                    ) =>
                {
                    walk.partial = true;
                }
                Err(e) => return Err(e.into()),
            }
        }
        walk.enter(&mut project.reader(), String::new())?;
        Ok(walk)
    }

    fn enter(&mut self, reader: &mut ProjectReader<'_>, path: String) -> Result<()> {
        let files = reader.scan(&path)?;
        self.entries = self.entries.checked_sub(files.len()).ok_or(Error::Limit)?;
        let bytes = files.iter().map(|f| f.name.len()).sum::<usize>();
        self.names = self.names.checked_sub(bytes).ok_or(Error::Limit)?;
        let mut before = 0;
        if let Some(ignore) = &mut self.ignore {
            before = ignore.patterns.len();
            if files
                .iter()
                .any(|f| f.name == ".gitignore" && !f.directory && !f.blocked)
            {
                let rules = join(&path, ".gitignore");
                match reader.read_tracked(&rules, self.rules.min(RULE_FILE)) {
                    Ok((bytes, _)) => {
                        self.rules -= bytes.len();
                        let base = Path::new("project");
                        ignore.add_patterns_buffer(
                            &bytes,
                            base.join(rules),
                            Some(base),
                            Default::default(),
                        )?;
                    }
                    // A later rule can undo an earlier one. Never use just a prefix.
                    Err(e) if e.kind() == ErrorKind::FileTooLarge => self.partial = true,
                    Err(e) => return Err(e.into()),
                }
            }
        }
        self.stack.push(Directory {
            path,
            entries: files.into_iter(),
            before,
        });
        Ok(())
    }

    /// At most one directory read per step, so cancellation also works when
    /// nearly everything is ignored or under empty directories.
    pub fn step(
        &mut self,
        reader: &mut ProjectReader<'_>,
        skip: impl FnOnce(&str) -> bool,
    ) -> Result<Step> {
        let Some(dir) = self.stack.last_mut() else {
            return Ok(Step::Done);
        };
        let Some(entry) = dir.entries.next() else {
            if let Some(ignore) = &mut self.ignore {
                ignore.patterns.truncate(dir.before);
            }
            self.stack.pop();
            return Ok(Step::Continue);
        };
        if entry.blocked {
            self.partial |= !entry.name.eq_ignore_ascii_case(".git");
            return Ok(Step::Continue);
        }
        let path = join(&dir.path, &entry.name);
        if skip(&path)
            || self.ignore.as_ref().is_some_and(|ignore| {
                ignore
                    .pattern_matching_relative_path(
                        path.as_bytes().as_bstr(),
                        Some(entry.directory),
                        gix_glob::pattern::Case::Sensitive,
                    )
                    .is_some_and(|m| !m.pattern.is_negative())
            })
        {
            return Ok(Step::Continue);
        }
        if !entry.directory {
            return Ok(Step::File {
                path,
                private: entry.private,
            });
        }
        if !entry.private {
            match self.enter(reader, path) {
                Ok(()) => {}
                Err(Error::Denied | Error::Missing) => self.partial = true,
                Err(error) => return Err(error),
            }
        }
        Ok(Step::Continue)
    }
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}
