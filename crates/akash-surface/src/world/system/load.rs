//! Who uses how much of the computer, worked out from a reading, and the words for it.
//!
//! A share is a part of what its group may use together, and the two groups have different
//! limits. So shares are only compared within a group, and memory is never added up, because
//! programs share some of it. What wasn't measured stays unknown: it never counts as nothing.

pub mod words;

use akash_proto::{MachineOwner, MachineReading, MachineScope};

/// From this share on, something is at work.
const BUSY: f32 = 5.0;
/// From this share on, it uses much.
const MUCH: f32 = 25.0;
/// From here on, whoever takes it is what the others wait for.
const MOST: f32 = 50.0;
/// Together they have all that they may use.
const FULL: f32 = 90.0;
/// Below both of these there is nothing worth a line, or worth stopping.
const LITTLE: (f32, u64) = (1.0, 100_000_000);
/// Fewer than this many lines aren't worth hiding.
const FEW: usize = 4;
/// Whoever is still busy so many readings after `Ctrl C` took no notice of it.
const PATIENCE: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Terminals,
    /// AkashOS and what runs for it.
    Rest,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Self::Terminals => "Terminals. 100% is all they may use together",
            Self::Rest => "AkashOS and agents. 100% is all they may use together",
        }
    }
}

/// All that one owner runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Load {
    pub owner: MachineOwner,
    pub group: Group,
    pub share: Option<f32>,
    pub memory: Option<u64>,
}

impl Load {
    fn is_busy(&self) -> bool {
        self.share.is_some_and(|share| share >= BUSY)
    }

    /// Too little for a line of its own, and nothing that anyone would want to stop.
    pub fn is_little(&self) -> bool {
        let (share, memory) = LITTLE;
        self.share.is_some_and(|it| it < share) && self.memory.is_some_and(|it| it < memory)
    }
}

/// What there is, or nothing where it can't be measured.
pub fn loads(reading: &MachineReading) -> Option<Vec<Load>> {
    if reading.current.scope == MachineScope::Unavailable {
        return None;
    }
    let mut loads: Vec<Load> = Vec::new();
    for one in &reading.workloads {
        if let Some(load) = loads.iter_mut().find(|load| load.owner == one.owner) {
            load.share = load
                .share
                .zip(one.processor_percent)
                .map(|(one, more)| one + more);
            load.memory = None;
            continue;
        }
        loads.push(Load {
            owner: one.owner.clone(),
            group: match one.scope {
                MachineScope::WorkspaceContainer => Group::Terminals,
                _ => Group::Rest,
            },
            share: one.processor_percent,
            memory: one.resident_bytes,
        });
    }
    Some(loads)
}

/// What someone did to a terminal from here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum News {
    /// `Ctrl C` went to it, and in so many readings since then it was still busy.
    Asked {
        at_ms: i64,
        busy: usize,
    },
    Closed {
        at_ms: i64,
    },
}

impl News {
    /// What is left of it after the next reading. Of what has stopped there is nothing to say.
    pub fn after(self, load: Option<&Load>) -> Option<Self> {
        let Self::Asked { at_ms, busy } = self else {
            return Some(self);
        };
        let load = load?;
        match load.share {
            None => Some(self),
            Some(_) if !load.is_busy() => None,
            Some(_) => Some(Self::Asked {
                at_ms,
                busy: busy + 1,
            }),
        }
    }

    /// `Ctrl C` didn't help.
    pub fn is_ignored(self) -> bool {
        matches!(
            self,
            Self::Asked {
                busy: PATIENCE..,
                ..
            }
        )
    }
}

/// Why something here has to wait.
#[derive(Debug, Clone, PartialEq)]
pub enum Cause {
    /// This one takes most of what its group may use.
    One(MachineOwner),
    /// So many terminals together, and none of them takes most of it.
    Terminals(usize),
}

pub fn cause(loads: &[Load]) -> Option<Cause> {
    [Group::Rest, Group::Terminals].iter().find_map(|group| {
        let all = || loads.iter().filter(|load| load.group == *group);
        if all().filter_map(|load| load.share).sum::<f32>() < FULL {
            return None;
        }
        let share = |load: &&Load| load.share.unwrap_or_default();
        let most = all().max_by(|a, b| share(a).total_cmp(&share(b)))?;
        if share(&most) > MOST {
            return Some(Cause::One(most.owner.clone()));
        }
        let busy = all().filter(|load| load.is_busy()).count();
        (*group == Group::Terminals).then_some(Cause::Terminals(busy))
    })
}

/// Whether one of these terminals has to wait for the one that takes most of what they may
/// use together, because it is at work as well.
pub fn is_waiting(
    loads: &[Load],
    most: &MachineOwner,
    own: impl Fn(&MachineOwner) -> bool,
) -> bool {
    let terminals = || loads.iter().filter(|load| load.group == Group::Terminals);
    terminals().any(|load| load.owner == *most)
        && terminals().any(|load| load.owner != *most && load.is_busy() && own(&load.owner))
}

/// The sentence that the lines below it don't say themselves.
pub fn lead(loads: &[Load]) -> Option<String> {
    match cause(loads) {
        Some(Cause::One(_)) => None,
        Some(Cause::Terminals(count)) => Some(format!(
            "{count} terminals are busy at once and use all they may."
        )),
        None => {
            let is_quiet = |load: &Load| load.share.is_some_and(|share| share < MUCH);
            let quiet = !loads.is_empty() && loads.iter().all(is_quiet);
            quiet.then(|| "Nothing here uses much right now.".into())
        }
    }
}

/// How the lines stand while the page is open. The order is made once: otherwise a line runs
/// away from under a hand, and `Enter` hits the wrong one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Order {
    owners: Vec<MachineOwner>,
    /// What used almost nothing back then, when there is enough of it to be put away.
    little: Vec<MachineOwner>,
    is_rest_first: bool,
    /// A share was known. The first reading of anything has none.
    is_made: bool,
}

impl Order {
    /// Takes in another reading. Once the order is made, new ones only come last.
    pub fn follow(&mut self, loads: &[Load]) {
        if !self.is_made {
            *self = Self::new(loads);
            return;
        }
        for load in loads {
            if !self.owners.contains(&load.owner) {
                self.owners.push(load.owner.clone());
            }
        }
    }

    fn new(loads: &[Load]) -> Self {
        let share = |load: &&Load| load.share.unwrap_or(-1.0);
        let mut sorted: Vec<&Load> = loads.iter().collect();
        sorted.sort_by(|a, b| share(b).total_cmp(&share(a)));
        let little = |load: &&Load| load.group == Group::Terminals && load.is_little();
        let little: Vec<_> = loads.iter().filter(little).collect();
        let owners = |all: &[&Load]| all.iter().map(|load| load.owner.clone()).collect();
        let is_rest = |load: &&Load| load.group == Group::Rest;
        Self {
            owners: owners(&sorted),
            little: match little.len() {
                FEW.. => owners(&little),
                _ => Vec::new(),
            },
            is_rest_first: match cause(loads) {
                Some(Cause::One(owner)) => {
                    loads.iter().filter(is_rest).any(|load| load.owner == owner)
                }
                _ => false,
            },
            is_made: loads.iter().any(|load| load.share.is_some()),
        }
    }

    /// Whether anything was known when it was made.
    pub fn is_made(&self) -> bool {
        self.is_made
    }

    pub fn groups(&self) -> [Group; 2] {
        match self.is_rest_first {
            true => [Group::Rest, Group::Terminals],
            false => [Group::Terminals, Group::Rest],
        }
    }

    /// Where a line stands. Every one that was in a reading has a place of its own.
    pub fn place(&self, owner: &MachineOwner) -> usize {
        let place = self.owners.iter().position(|it| it == owner);
        place.unwrap_or(self.owners.len())
    }

    /// Who of a group has a line, and how many share the last one, because they use almost
    /// nothing. Who `stays` has one all the same.
    pub fn lines(
        &self,
        group: Group,
        loads: &[Load],
        stays: impl Fn(&MachineOwner) -> bool,
    ) -> (Vec<MachineOwner>, usize) {
        let mut all: Vec<&Load> = loads.iter().filter(|load| load.group == group).collect();
        let count = all.len();
        all.retain(|load| {
            stays(&load.owner) || !load.is_little() || !self.little.contains(&load.owner)
        });
        all.sort_by_key(|load| self.place(&load.owner));
        let lines: Vec<_> = all.into_iter().map(|load| load.owner.clone()).collect();
        let away = count - lines.len();
        (lines, away)
    }
}

#[cfg(test)]
mod tests;
