//! What has to happen to get from what is there now to what was there back then. The preview
//! and the restore both ask this, so that they can't disagree.

use std::collections::BTreeMap;

use akash_kernel::RecoveryFolder;

use crate::{
    Result,
    progress::Amount,
    store::View,
    tree::{self, Folder, Listing, Node, Raw},
};

/// What has to happen at one place.
pub(crate) enum Step<'n> {
    Nothing,
    /// On into a folder that is on both sides.
    Into(&'n Folder, &'n Folder),
    ComeBack(&'n Node),
    /// The first has to become the second. Neither is a folder.
    ChangeBack(&'n Node, &'n Node),
    /// The same, when one of them is a folder.
    Swap(&'n Node, &'n Node),
    GoAway(&'n Node),
    /// What is there now isn't saved, so nobody could undo its loss.
    Blocked,
}

/// Which part of a project a folder belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Area {
    Files,
    /// Git's own folder.
    Git,
    /// Where Git keeps those of its submodules, each at a path of its own.
    Modules,
    /// Commits and contents. More of them than needed do no harm, so none goes away.
    Objects,
    /// The rest of what Git stores.
    Pointers,
}

impl Area {
    /// The area of what is in the folder `name`.
    pub fn inside(self, name: &Raw) -> Self {
        match (self, &*name.0) {
            (Self::Files, b".git") => Self::Git,
            (Self::Files, _) => Self::Files,
            (Self::Objects, _) | (Self::Git | Self::Modules, b"objects") => Self::Objects,
            (Self::Git, b"modules") => Self::Modules,
            // A branch can be called `objects`.
            (Self::Modules, b"refs" | b"logs") => Self::Pointers,
            (Self::Modules, _) => Self::Modules,
            (Self::Git | Self::Pointers, _) => Self::Pointers,
        }
    }

    /// The same when all of that folder goes away, and the objects in it too.
    pub fn leaving(self, name: &Raw) -> Self {
        match self.inside(name) {
            Self::Files => Self::Files,
            _ => Self::Pointers,
        }
    }
}

/// What goes away along with something.
pub(crate) struct Leaving {
    pub files: u64,
    /// Whether nothing of it stays behind.
    pub all: bool,
    /// Whether a Git folder is in it.
    pub history: bool,
}

pub(crate) struct Plan<'a> {
    pub view: &'a View<'a>,
    /// Whether commits, branches and stashes go back too. A Git folder that is missing comes
    /// back in any case.
    pub history: bool,
}

impl Plan<'_> {
    /// `area` is the one of the folder in which `name` is.
    pub fn step<'n>(
        &self,
        area: Area,
        name: &Raw,
        now: Option<&'n Node>,
        then: Option<&'n Node>,
    ) -> Result<Step<'n>> {
        let stays = match area.inside(name) {
            Area::Git => !self.history && now.is_some(),
            Area::Objects => then.is_none(),
            _ => false,
        };
        if stays || same(now, then) {
            return Ok(Step::Nothing);
        }
        Ok(match (now, then) {
            (None, None) | (_, Some(Node::NotSaved(_))) => Step::Nothing,
            (None, Some(then)) => Step::ComeBack(then),
            (Some(now), None) if now.is_certain() => Step::GoAway(now),
            (Some(Node::Folder(now)), Some(Node::Folder(then))) => Step::Into(now, then),
            (Some(now), Some(then)) if then.is_certain() => {
                if !now.is_certain() || !self.leaving(area.leaving(name), now)?.all {
                    Step::Blocked
                } else if now.is_folder() || then.is_folder() {
                    Step::Swap(now, then)
                } else {
                    Step::ChangeBack(now, then)
                }
            }
            (Some(_), _) => Step::Nothing,
        })
    }

    /// What goes away with this when nothing was in its place. `area` is the one inside.
    pub fn leaving(&self, area: Area, node: &Node) -> Result<Leaving> {
        let mut sum = Leaving {
            files: 0,
            all: true,
            history: false,
        };
        let Node::Folder(folder) = node else {
            sum.files = 1;
            return Ok(sum);
        };
        for (name, node) in &self.view.listing(&folder.listing)?.0 {
            sum.history |= area.inside(name) == Area::Git;
            let Step::GoAway(node) = self.step(area, name, Some(node), None)? else {
                sum.all = false;
                continue;
            };
            let inner = self.leaving(area.leaving(name), node)?;
            sum.files += inner.files;
            sum.all &= inner.all;
            sum.history |= inner.history;
        }
        Ok(sum)
    }

    /// What comes back with this.
    pub fn coming(&self, node: &Node) -> Result<Amount> {
        let mut sum = Amount::default();
        match node {
            Node::File(file) => {
                sum.files = 1;
                sum.bytes = file.bytes;
            }
            Node::Link(_) => sum.files = 1,
            Node::NotSaved(_) => {}
            Node::Folder(folder) => {
                for (_, node) in &self.view.listing(&folder.listing)?.0 {
                    sum += self.coming(node)?;
                }
            }
        }
        Ok(sum)
    }

    /// Whether one of these Git folders has other commits, branches or stashes. The rest of
    /// what is in them also changes when someone only looks.
    pub fn history_differs(&self, one: Option<&Node>, other: Option<&Node>) -> Result<bool> {
        if same(one, other) {
            return Ok(false);
        }
        let (Some(Node::Folder(one)), Some(Node::Folder(other))) = (one, other) else {
            return Ok(true);
        };
        for path in [
            "HEAD",
            "refs",
            "packed-refs",
            "reftable",
            "logs/refs/stash",
            "modules",
            "worktrees",
        ] {
            let find = |folder: &Folder| tree::find(self.view, folder.listing, path);
            if !same(find(one)?.as_ref(), find(other)?.as_ref()) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Whether nothing has to happen to get from one to the other.
pub(crate) fn same(one: Option<&Node>, other: Option<&Node>) -> bool {
    match (one, other) {
        (Some(Node::File(one)), Some(Node::File(other))) => {
            one.mode == other.mode && one.pieces == other.pieces
        }
        _ => one == other,
    }
}

/// Which names have only been spelled in another way since, each with how it is spelled now.
/// Where upper and lower case are the same, `read.me` can have become `Read.me`.
pub(crate) fn respelled(
    folder: &RecoveryFolder,
    now: &Listing,
    then: &Listing,
) -> BTreeMap<Raw, Raw> {
    let mut found = BTreeMap::new();
    if now.names().all(|name| then.get(&name.0).is_some()) {
        return found;
    }
    for name in then.names().filter(|name| now.get(&name.0).is_none()) {
        let there = name.os().and_then(|name| folder.spelled(name).ok()?);
        if let Some(there) = there.and_then(|there| Raw::new(&there))
            && now.get(&there.0).is_some()
            && then.get(&there.0).is_none()
        {
            found.insert(name.clone(), there);
        }
    }
    found
}
