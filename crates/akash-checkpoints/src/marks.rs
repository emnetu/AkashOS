//! Which files are known to be as they were saved, so that nobody has to read them again.

use std::{
    collections::HashSet,
    hash::{BuildHasher, RandomState},
};

use akash_kernel::Fingerprint;

use crate::tree::Kept;

/// Says that the file with this fingerprint had exactly this content. It is long enough
/// that no two of them are ever the same, and short because a project can have half a
/// million files.
pub(crate) type Mark = [u64; 2];

/// Those of the files in the newest checkpoint of a whole project. Never stored:
/// [`RecoveryFile::shows_changes`](akash_kernel::RecoveryFile::shows_changes) only promises
/// something until the machine starts again.
#[derive(Default)]
pub(crate) struct Marks {
    marks: HashSet<Mark>,
    keys: [RandomState; 2],
}

impl Marks {
    /// Doesn't depend on where the file is, so another file in its place never has the same.
    pub fn mark(&self, print: &Fingerprint, content: &Kept) -> Mark {
        self.keys
            .each_ref()
            .map(|key| key.hash_one((print, content)))
    }

    pub fn has(&self, mark: &Mark) -> bool {
        self.marks.contains(mark)
    }

    /// Forgets all others.
    pub fn replace(&mut self, marks: HashSet<Mark>) {
        self.marks = marks;
    }
}
