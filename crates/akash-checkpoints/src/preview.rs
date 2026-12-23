//! What going back to a checkpoint would do, without doing any of it.

use std::{
    collections::{BTreeSet, HashSet},
    mem,
};

use akash_kernel::RecoveryFolder;
use akash_proto::{
    CheckpointId, RestoreEntry, RestoreList, RestorePreview, RestoreSkipped, RestoreSkippedWhy,
};

use crate::{
    Error, Result,
    plan::{Area, Plan, Step, respelled},
    progress::Amount,
    seal::Name,
    tree::{self, Listing, MOST_NAMED, Node, Raw, Whole},
};

pub(crate) fn preview(
    plan: &Plan,
    root: &RecoveryFolder,
    seen: CheckpointId,
    now: &Whole,
    then: &Whole,
) -> Result<RestorePreview> {
    let listings = (
        plan.view.listing(&now.root)?,
        plan.view.listing(&then.root)?,
    );
    let look = Look::at(plan, root, &listings.0, &listings.1)?;

    let blocked: HashSet<_> = look.blocked.iter().map(|it| &it.path).collect();
    let git_stays = !plan.history && listings.0.get(b".git").is_some();
    let mut known = HashSet::new();
    let mut not_covered = Vec::new();
    for missing in then.inside.not_saved.iter().chain(&now.inside.not_saved) {
        let in_git = missing.path.split('/').any(|name| name == ".git");
        if !(in_git && git_stays) && !blocked.contains(&missing.path) && known.insert(&missing.path)
        {
            not_covered.push(missing.clone());
        }
    }
    not_covered.sort_by(|a, b| a.path.cmp(&b.path));
    let unnamed = |whole: &Whole| {
        let inside = &whole.inside;
        inside.not_saved_count - inside.not_saved.len() as u64
    };
    let not_covered_count = not_covered.len() as u64 + unnamed(now).max(unnamed(then));
    not_covered.truncate(MOST_NAMED);

    let Lists {
        comes_back,
        changes_back,
        goes_away,
    } = look.lists;
    let swapped = comes_back.files.min(goes_away.files);
    let other_project = swapped > 4
        && common(plan, &listings.0, &listings.1, swapped.div_ceil(10))? < swapped.div_ceil(10);
    Ok(RestorePreview {
        seen,
        comes_back,
        changes_back,
        goes_away,
        blocked: look.blocked,
        blocked_count: look.blocked_count,
        not_covered,
        not_covered_count,
        history_changed: look.history_changed,
        other_project,
    })
}

/// How much there is to do to get from one to the other.
pub(crate) fn amount(
    plan: &Plan,
    root: &RecoveryFolder,
    now: &Name,
    then: &Name,
) -> Result<Amount> {
    let (now, then) = (plan.view.listing(now)?, plan.view.listing(then)?);
    let look = Look::at(plan, root, &now, &then)?;
    let lists = [
        look.lists.comes_back,
        look.lists.changes_back,
        look.lists.goes_away,
    ];
    Ok(Amount {
        files: lists.iter().map(|list| list.files).sum(),
        bytes: look.bytes,
    })
}

#[derive(Default)]
struct Lists {
    comes_back: RestoreList,
    changes_back: RestoreList,
    goes_away: RestoreList,
}

struct Look<'a> {
    plan: &'a Plan<'a>,
    path: Vec<Raw>,
    lists: Lists,
    /// What has to be written.
    bytes: u64,
    blocked: Vec<RestoreSkipped>,
    blocked_count: u64,
    history_changed: bool,
}

impl<'a> Look<'a> {
    fn at(
        plan: &'a Plan<'a>,
        root: &RecoveryFolder,
        now: &Listing,
        then: &Listing,
    ) -> Result<Self> {
        let mut look = Self {
            plan,
            path: Vec::new(),
            lists: Lists::default(),
            bytes: 0,
            blocked: Vec::new(),
            blocked_count: 0,
            history_changed: false,
        };
        look.folder(Some(root), Area::Files, now, then)?;
        Ok(look)
    }

    /// `folder` is the real one, if it can be opened.
    fn folder(
        &mut self,
        folder: Option<&RecoveryFolder>,
        area: Area,
        now: &Listing,
        then: &Listing,
    ) -> Result<()> {
        let spelled = folder.map(|folder| respelled(folder, now, then));
        let spelled = spelled.unwrap_or_default();
        let old: HashSet<_> = spelled.values().collect();
        let names: BTreeSet<_> = now.names().chain(then.names()).collect();
        for name in names.into_iter().filter(|name| !old.contains(name)) {
            let spelled = spelled.get(name);
            let now = now.get(&spelled.unwrap_or(name).0);
            let then = then.get(&name.0);
            self.path.push(name.clone());
            let before = self.lists.changes_back.entries_count;
            match self.place(folder, area, name, now, then) {
                Err(Error::Damaged) => self.blocked(RestoreSkippedWhy::Damaged),
                looked => looked?,
            }
            if let (Some(_), Some(then)) = (spelled, then)
                && self.lists.changes_back.entries_count == before
            {
                let path = self.shown(then);
                add(
                    &mut self.lists.changes_back,
                    path,
                    u64::from(!then.is_folder()),
                );
            }
            self.path.pop();
        }
        Ok(())
    }

    fn place(
        &mut self,
        folder: Option<&RecoveryFolder>,
        area: Area,
        name: &Raw,
        now: Option<&Node>,
        then: Option<&Node>,
    ) -> Result<()> {
        if now.is_some() && area.inside(name) == Area::Git {
            self.history_changed |= self.plan.history_differs(now, then)?;
        }
        let plan = self.plan;
        let listing = |of: &tree::Folder| plan.view.listing(&of.listing);
        match plan.step(area, name, now, then)? {
            Step::Nothing => {}
            Step::Blocked => self.blocked(RestoreSkippedWhy::InTheWay),
            Step::Into(now, then) => {
                let listings = (listing(now)?, listing(then)?);
                if now.changes_mode(then) {
                    let path = tree::shown(&self.path) + "/";
                    add(&mut self.lists.changes_back, path, 0);
                }
                let git = area.inside(name) == Area::Git;
                self.inside(
                    folder,
                    name,
                    git,
                    area.inside(name),
                    &listings.0,
                    &listings.1,
                )?;
            }
            Step::ComeBack(then) => {
                let coming = self.plan.coming(then)?;
                let path = self.shown(then);
                add(&mut self.lists.comes_back, path, coming.files);
                self.bytes += coming.bytes;
            }
            Step::ChangeBack(_, then) => {
                let path = self.shown(then);
                add(&mut self.lists.changes_back, path, 1);
                self.bytes += self.plan.coming(then)?.bytes;
            }
            Step::Swap(now, then) => {
                let (leaving, coming) = (
                    self.plan.leaving(area.leaving(name), now)?,
                    self.plan.coming(then)?,
                );
                self.history_changed |= leaving.history;
                let paths = (self.shown(now), self.shown(then));
                add(&mut self.lists.goes_away, paths.0, leaving.files);
                add(&mut self.lists.comes_back, paths.1, coming.files);
                self.bytes += coming.bytes;
            }
            Step::GoAway(now) => {
                let leaving = self.plan.leaving(area.leaving(name), now)?;
                self.history_changed |= leaving.history;
                match now {
                    Node::Folder(now) if !leaving.all => {
                        let now = listing(now)?;
                        let git = area.inside(name) == Area::Git;
                        let nothing = Listing::default();
                        self.inside(folder, name, git, area.leaving(name), &now, &nothing)?;
                    }
                    _ => {
                        let path = self.shown(now);
                        add(&mut self.lists.goes_away, path, leaving.files);
                    }
                }
            }
        }
        Ok(())
    }

    /// What is in the folder `name`. In Git's own, everything together is one entry.
    fn inside(
        &mut self,
        folder: Option<&RecoveryFolder>,
        name: &Raw,
        git: bool,
        inside: Area,
        now: &Listing,
        then: &Listing,
    ) -> Result<()> {
        let folder = folder.and_then(|folder| folder.folder(name.os()?).ok());
        if !git {
            return self.folder(folder.as_ref(), inside, now, then);
        }
        let around = mem::take(&mut self.lists);
        let looked = self.folder(folder.as_ref(), inside, now, then);
        let inner = mem::replace(&mut self.lists, around);
        let path = tree::shown(&self.path) + "/";
        for (list, inner) in [
            (&mut self.lists.comes_back, inner.comes_back),
            (&mut self.lists.changes_back, inner.changes_back),
            (&mut self.lists.goes_away, inner.goes_away),
        ] {
            if inner.entries_count > 0 {
                add(list, path.clone(), inner.files);
            }
        }
        looked
    }

    fn shown(&self, node: &Node) -> String {
        let mut path = tree::shown(&self.path);
        if node.is_folder() {
            path.push('/');
        }
        path
    }

    fn blocked(&mut self, why: RestoreSkippedWhy) {
        self.blocked_count += 1;
        if self.blocked.len() < MOST_NAMED {
            let path = tree::shown(&self.path);
            self.blocked.push(RestoreSkipped { path, why });
        }
    }
}

fn add(list: &mut RestoreList, path: String, files: u64) {
    list.entries_count += 1;
    list.files += files;
    if list.entries.len() < MOST_NAMED {
        list.entries.push(RestoreEntry { path, files });
    }
}

/// How many places outside of Git's folders are taken on both sides. Stops at `most`.
fn common(plan: &Plan, now: &Listing, then: &Listing, most: u64) -> Result<u64> {
    let mut common = 0;
    for (name, now) in now.0.iter().filter(|(name, _)| name.0 != b".git") {
        if common >= most {
            break;
        }
        common += match (now, then.get(&name.0)) {
            (Node::Folder(now), Some(Node::Folder(then))) => {
                let now = plan.view.listing(&now.listing)?;
                let then = plan.view.listing(&then.listing)?;
                self::common(plan, &now, &then, most - common)?
            }
            (_, then) => u64::from(then.is_some()),
        };
    }
    Ok(common)
}
