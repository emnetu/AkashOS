//! How far the work on whole projects is, for whoever waits for it.

use std::ops::AddAssign;

use akash_proto::CheckpointDoing;
use tokio::sync::watch;

/// One project that is being saved or put back right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Work {
    /// The newest has the highest one.
    number: u64,
    /// See [`akash_kernel::Project::identity`].
    pub project: String,
    pub doing: CheckpointDoing,
    pub files: u64,
    /// All of them, as soon as they are counted.
    pub of: Option<u64>,
    done: u64,
    all: u64,
}

impl Work {
    /// Large files take longer, so this isn't the share of the files.
    pub fn percent(&self) -> u8 {
        // More can come while it goes on. All of it is only done when this is gone.
        (self.done * 100 / self.all.max(1)).min(99) as u8
    }

    /// In bytes. A file takes as long as this many more of them: when it is saved, most of
    /// the time goes into its content, and when it comes back, into the file itself.
    fn cost(&self, amount: Amount) -> u64 {
        let file = match self.doing {
            CheckpointDoing::GoingBack { .. } => 256 << 10,
            CheckpointDoing::Waiting | CheckpointDoing::Saving => 4 << 10,
        };
        amount.files * file + amount.bytes
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Amount {
    pub files: u64,
    pub bytes: u64,
}

impl AddAssign for Amount {
    fn add_assign(&mut self, other: Self) {
        self.files += other.files;
        self.bytes += other.bytes;
    }
}

pub(crate) type Works = watch::Sender<Vec<Work>>;

/// Says how far one piece of work is, for as long as this exists.
pub(crate) struct Meter {
    works: Works,
    number: u64,
}

impl Meter {
    /// It waits until [`Self::start`].
    pub fn new(works: &Works, project: &str) -> Self {
        let mut number = 0;
        works.send_modify(|works| {
            number = works.last().map_or(0, |last| last.number + 1);
            works.push(Work {
                number,
                project: project.into(),
                doing: CheckpointDoing::Waiting,
                files: 0,
                of: None,
                done: 0,
                all: 0,
            });
        });
        Self {
            works: works.clone(),
            number,
        }
    }

    pub fn start(&self, doing: CheckpointDoing) {
        self.change(|work| {
            work.doing = doing;
            work.files = 0;
            work.of = None;
            work.done = 0;
            work.all = 0;
        });
    }

    /// How much there is to do, once that is known.
    pub fn all(&self, all: Amount) {
        self.change(|work| {
            work.of = Some(all.files);
            work.all = work.cost(all);
        });
    }

    pub fn add(&self, amount: Amount) {
        self.change(|work| {
            work.files += amount.files;
            work.of = work.of.map(|of| of.max(work.files));
            work.done += work.cost(amount);
        });
    }

    fn change(&self, change: impl FnOnce(&mut Work)) {
        self.works.send_modify(|works| {
            if let Some(mine) = works.iter_mut().find(|work| work.number == self.number) {
                change(mine);
            }
        });
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        let mine = self.number;
        self.works
            .send_modify(|works| works.retain(|work| work.number != mine));
    }
}

/// The turn of a project hasn't come yet, for as long as this exists.
pub struct Waiting(#[expect(dead_code, reason = "says so until it is dropped")] pub(crate) Meter);
