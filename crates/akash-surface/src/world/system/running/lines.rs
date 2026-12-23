//! Which lines the page about the computer has, and which one someone is at.
//!
//! The numbers move with every reading, the lines don't: their order is made once, when the
//! page opens.

use akash_proto::MachineOwner;
use leptos::prelude::*;

use crate::world::{
    state::World,
    system::{
        load::{self, Cause, Group, Order},
        machine::Machine,
    },
};

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Of(MachineOwner),
    /// All that use almost nothing, together.
    Little,
}

impl Line {
    /// Its name for the browser.
    pub fn id(&self) -> String {
        let name = match self {
            Self::Of(owner) => format!("{owner:?}"),
            Self::Little => "little".into(),
        };
        let fits = |c: &char| c.is_alphanumeric() || matches!(c, '-' | '_');
        format!("running-{}", name.chars().filter(fits).collect::<String>())
    }
}

#[derive(Clone, Copy)]
pub struct Lines {
    world: World,
    machine: Machine,
    order: StoredValue<Order>,
    /// The groups that have any, and the lines of each.
    groups: RwSignal<Vec<(Group, Vec<Line>)>>,
    /// How many share the last one.
    pub away: RwSignal<usize>,
    pub at: RwSignal<Option<Line>>,
    /// Where that one stood. It may be gone by now.
    stood: StoredValue<usize>,
    is_whole: RwSignal<bool>,
    /// A sentence stood above them when the page opened, and keeps its place.
    pub has_lead: RwSignal<bool>,
}

/// Sets a signal without a word to anybody if nothing changes.
fn put<T: PartialEq + Send + Sync + 'static>(signal: RwSignal<T>, value: T) {
    signal.maybe_update(|now| {
        let is_new = *now != value;
        *now = value;
        is_new
    });
}

impl Lines {
    pub fn of(world: World) -> Self {
        world.lasting(|| {
            use_context().unwrap_or_else(|| {
                let lines = Self {
                    world,
                    machine: Machine::of(world),
                    order: StoredValue::default(),
                    groups: RwSignal::default(),
                    away: RwSignal::new(0),
                    at: RwSignal::new(None),
                    stood: StoredValue::new(0),
                    is_whole: RwSignal::new(false),
                    has_lead: RwSignal::new(false),
                };
                provide_context(lines);
                lines
            })
        })
    }

    /// Someone comes to look, so the order is made anew.
    pub fn begin(self) {
        self.machine.begin();
        self.order.set_value(Order::default());
        self.is_whole.set(false);
        untrack(|| self.follow());
    }

    /// Takes in another reading.
    pub fn follow(self) {
        let loads = self.machine.lines();
        let is_whole = self.is_whole.get();
        let was_made = self.order.with_value(Order::is_made);
        if let Some(place) = self.place() {
            self.stood.set_value(place);
        }
        // Nobody loses a line of their own while someone looks.
        let before = match was_made {
            true => self.all(),
            false => Vec::new(),
        };
        let stays = |owner: &MachineOwner| {
            is_whole
                || self.machine.news(owner).is_some()
                || before.contains(&Line::Of(owner.clone()))
        };
        self.order.update_value(|order| order.follow(&loads));
        let mut away = 0;
        let mut groups = Vec::new();
        self.order.with_value(|order| {
            for group in order.groups() {
                let (owners, little) = order.lines(group, &loads, stays);
                let mut lines: Vec<Line> = owners.into_iter().map(Line::Of).collect();
                lines.extend((little > 0).then_some(Line::Little));
                away += little;
                if !lines.is_empty() {
                    groups.push((group, lines));
                }
            }
        });
        put(self.away, away);
        put(self.groups, groups);
        if !was_made {
            let measured = self.machine.measured();
            put(self.has_lead, load::lead(&measured).is_some());
            put(self.at, self.first(load::cause(&measured)));
        }
    }

    /// What is to blame. Without that it's a terminal of the project where someone is, because
    /// then there is no reason to take them anywhere.
    fn first(self, cause: Option<Cause>) -> Option<Line> {
        if let Some(Cause::One(owner)) = cause {
            return Some(Line::Of(owner));
        }
        let here = self.world.here().map(|place| place.key);
        let is_here = |line: &&Line| match line {
            Line::Of(owner) => {
                let place = self.machine.place(self.world, owner);
                place.is_some_and(|place| Some(place.key) == here)
            }
            Line::Little => false,
        };
        let lines = self.all();
        lines.iter().find(is_here).or(lines.first()).cloned()
    }

    pub fn groups(self) -> Vec<Group> {
        self.groups
            .with(|groups| groups.iter().map(|(group, _)| *group).collect())
    }

    pub fn of_group(self, group: Group) -> Vec<Line> {
        let its = |groups: &Vec<(Group, Vec<Line>)>| {
            let mut groups = groups.iter();
            groups.find(|(it, _)| *it == group).map(|it| it.1.clone())
        };
        self.groups.with(its).unwrap_or_default()
    }

    fn all(self) -> Vec<Line> {
        let all = |groups: &Vec<(Group, Vec<Line>)>| {
            let lines = groups.iter().flat_map(|(_, lines)| lines);
            lines.cloned().collect()
        };
        self.groups.with_untracked(all)
    }

    /// Where the line someone is at stands, if it's still there.
    fn place(self) -> Option<usize> {
        let at = self.at.get_untracked()?;
        self.all().into_iter().position(|line| line == at)
    }

    /// The line someone is at, if it's still there.
    pub fn current(self) -> Option<Line> {
        self.place().and_then(|_| self.at.get_untracked())
    }

    /// Goes so many lines down, or up. From a line that is gone it goes to its neighbours.
    pub fn turn(self, by: isize) {
        let all = self.all();
        let from = match self.place() {
            Some(place) => place as isize,
            None if by > 0 => self.stood.get_value() as isize - 1,
            None => self.stood.get_value() as isize,
        };
        let to = from
            .saturating_add(by)
            .clamp(0, all.len().max(1) as isize - 1);
        if let Some(line) = all.get(to as usize) {
            put(self.at, Some(line.clone()));
        }
    }

    /// A line for each of those that use almost nothing, and on to the first of them.
    pub fn show_all(self) {
        let before = self.all();
        self.is_whole.set(true);
        untrack(|| self.follow());
        let more = self.all().into_iter().find(|line| !before.contains(line));
        put(self.at, more);
    }
}
