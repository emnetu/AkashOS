//! The last reading of the computer, what its terminals are called, and what someone can do to
//! one of them. All of it is known whether or not anybody looks at it.

use std::{collections::HashMap, mem};

use akash_proto::{
    Boot, MachineOwner, MachineReading, SessionId, TerminalClose, TerminalInput, TerminalSession,
};
use leptos::{prelude::*, task::spawn_local};

use super::{
    load::{
        self, Group, Load, News,
        words::{self, Computer},
    },
    page,
};
use crate::{
    live::{self, Refused},
    world::{
        agents,
        state::{Place, World},
    },
};

/// The page about it.
pub const PAGE: &str = "running";

/// What the last reading said.
#[derive(Debug, Clone, PartialEq)]
pub enum Now {
    /// None has come yet.
    Unheard,
    /// Nothing can be measured here.
    Blind,
    Measured(Vec<Load>),
}

#[derive(Clone, Copy)]
pub struct Machine {
    pub now: RwSignal<Now>,
    news: RwSignal<HashMap<SessionId, News>>,
    /// In the order they were opened, because that's how they are called.
    terminals: RwSignal<Vec<TerminalSession>>,
    /// Those that the service doesn't know either.
    strangers: StoredValue<Vec<SessionId>>,
    is_asking: StoredValue<bool>,
    is_acting: StoredValue<bool>,
    at_ms: StoredValue<i64>,
}

fn session(owner: &MachineOwner) -> Option<&SessionId> {
    match owner {
        MachineOwner::Terminal { session_id } => Some(session_id),
        _ => None,
    }
}

fn has(all: &[TerminalSession], id: &SessionId) -> bool {
    all.iter().any(|it| it.session_id == *id)
}

impl Machine {
    pub fn of(world: World) -> Self {
        world.lasting(|| {
            use_context().unwrap_or_else(|| {
                let machine = Self {
                    now: RwSignal::new(Now::Unheard),
                    news: RwSignal::default(),
                    terminals: RwSignal::new(world.shell.terminals.get_untracked()),
                    strangers: StoredValue::default(),
                    is_asking: StoredValue::new(false),
                    is_acting: StoredValue::new(false),
                    at_ms: StoredValue::new(0),
                };
                provide_context(machine);
                machine
            })
        })
    }

    pub fn hears(self, world: World, reading: &MachineReading) {
        self.at_ms.set_value(reading.current.at_ms);
        let Some(mut loads) = load::loads(reading) else {
            return self
                .now
                .maybe_update(|now| mem::replace(now, Now::Blind) != Now::Blind);
        };
        self.news.maybe_update(|news| {
            let before = news.clone();
            news.retain(|id, one| {
                let load = loads.iter().find(|load| session(&load.owner) == Some(id));
                let after = one.after(load);
                *one = after.unwrap_or(*one);
                after.is_some()
            });
            *news != before
        });
        // This reading may have been on its way when somebody closed one.
        self.news.with_untracked(|news| {
            loads.retain(|load| {
                let one = session(&load.owner).and_then(|id| news.get(id));
                !matches!(one, Some(News::Closed { .. }))
            });
        });
        self.learn(world, &loads);
        self.now.set(Now::Measured(loads));
    }

    /// Asks the service about terminals that were opened after the window was.
    fn learn(self, world: World, loads: &[Load]) {
        if super::sample_or_loading_now(world) {
            return;
        }
        let mut new: Vec<_> = loads.iter().filter_map(|it| session(&it.owner)).collect();
        self.terminals
            .with_untracked(|all| new.retain(|id| !has(all, id)));
        self.strangers
            .with_value(|all| new.retain(|id| !all.contains(id)));
        if new.is_empty() || self.is_asking.get_value() {
            return;
        }
        self.is_asking.set_value(true);
        let mut new: Vec<SessionId> = new.into_iter().cloned().collect();
        spawn_local(async move {
            if super::sample_or_loading_now(world) {
                self.is_asking.set_value(false);
                return;
            }
            let path = format!("/api/boot?utc_offset_min={}", world.shell.offset_min);
            let answer = live::get::<Boot>(&path).await;
            self.is_asking.set_value(false);
            if super::sample_or_loading_now(world) {
                return;
            }
            let Ok(boot) = answer else {
                return;
            };
            let mut all = boot.live.terminals;
            new.retain(|id| !has(&all, id));
            self.strangers.set_value(new);
            self.terminals.update(|known| {
                // Nobody's name changes while someone looks at it.
                if page::is_open(world, PAGE) {
                    all.retain(|it| !has(known, &it.session_id));
                    known.append(&mut all);
                } else {
                    *known = all;
                }
            });
        });
    }

    /// Everything that is in the newest reading.
    pub fn measured(self) -> Vec<Load> {
        self.now.with(|now| match now {
            Now::Measured(loads) => loads.clone(),
            _ => Vec::new(),
        })
    }

    /// What one of them uses in the newest reading.
    pub fn load(self, owner: &MachineOwner) -> Option<Load> {
        self.now.with(|now| match now {
            Now::Measured(loads) => loads.iter().find(|load| load.owner == *owner).cloned(),
            _ => None,
        })
    }

    /// Someone comes to look. What was closed the last time is gone by now, and those that are
    /// left are counted anew.
    pub fn begin(self) {
        self.news
            .update(|news| news.retain(|_, one| !matches!(one, News::Closed { .. })));
        let there = untrack(|| self.measured());
        self.terminals.update(|all| {
            all.retain(|it| {
                let mut there = there.iter();
                there.any(|load| session(&load.owner) == Some(&it.session_id))
            });
        });
    }

    /// Everything that has a line, also what was closed just now.
    pub fn lines(self) -> Vec<Load> {
        let mut lines = self.measured();
        self.news.with(|news| {
            for (id, one) in news {
                if let News::Closed { .. } = one {
                    lines.push(Load {
                        owner: MachineOwner::Terminal {
                            session_id: id.clone(),
                        },
                        group: Group::Terminals,
                        share: None,
                        memory: None,
                    });
                }
            }
        });
        lines
    }

    pub fn news(self, owner: &MachineOwner) -> Option<News> {
        let id = session(owner)?;
        self.news.with(|news| news.get(id).copied())
    }

    /// Where a terminal belongs, and which one of that project it is.
    fn origin(self, world: World, owner: &MachineOwner) -> Option<(Place, usize)> {
        let id = session(owner)?;
        self.terminals.with(|all| {
            let at = all.iter().position(|it| it.session_id == *id)?;
            let project = &all[at].project_id;
            let its = all[..=at].iter().filter(|it| it.project_id == *project);
            Some((world.place_of(project)?, its.count()))
        })
    }

    pub fn place(self, world: World, owner: &MachineOwner) -> Option<Place> {
        self.origin(world, owner).map(|(place, _)| place)
    }

    /// How a sentence calls someone.
    pub fn who(self, world: World, owner: &MachineOwner) -> String {
        match self.origin(world, owner) {
            Some((place, nth)) => words::terminal(Some(&place.called()), nth),
            None => words::other(owner),
        }
    }

    /// Why it's slow, in one sentence, for someone who is where they are now. Where nothing can
    /// be measured the page has the rest.
    pub fn why(self, world: World) -> Option<String> {
        let here = world.here().map(|place| place.key);
        let is_here = |owner: &MachineOwner| {
            let place = self.place(world, owner);
            place.is_some_and(|place| Some(place.key) == here)
        };
        self.now.with(|now| match now {
            Now::Unheard => None,
            Now::Blind => {
                let first = Computer::here().blind().split_inclusive('.').next();
                first.map(Into::into)
            }
            Now::Measured(loads) => words::why(loads, |owner| self.who(world, owner), is_here),
        })
    }

    /// Presses `Ctrl C` in a terminal.
    pub fn stop(self, world: World, owner: &MachineOwner) {
        self.act(world, owner, false);
    }

    /// Ends a terminal and everything that runs in it.
    pub fn close(self, world: World, owner: &MachineOwner) {
        self.act(world, owner, true);
    }

    fn act(self, world: World, owner: &MachineOwner, closes: bool) {
        if super::sample_or_loading_now(world) {
            return;
        }
        let Some(id) = session(owner).cloned() else {
            return;
        };
        // A second press could hit what runs there by then.
        let was_acting = |is: &mut bool| mem::replace(is, true);
        if self.is_acting.try_update_value(was_acting) != Some(false) {
            return;
        }
        let who = untrack(|| self.who(world, owner));
        spawn_local(async move {
            if super::sample_or_loading_now(world) {
                self.is_acting.set_value(false);
                return;
            }
            let answer = match closes {
                true => close(id.clone()).await,
                false => press_ctrl_c(id.clone()).await,
            };
            self.is_acting.set_value(false);
            if super::sample_or_loading_now(world) {
                return;
            }
            if let Err(refused) = answer {
                return world.trouble(refused.message);
            }
            let how = match closes {
                true => "A closed terminal doesn't come back. Open a new one.",
                false => "Ctrl C can't be taken back. Start it again in the terminal.",
            };
            agents::undo_elsewhere(world, how);
            let at_ms = self.at_ms.get_value();
            let (news, said) = match closes {
                true => (News::Closed { at_ms }, format!("{who} is closed.")),
                false => {
                    let who = words::inside(&who);
                    let news = News::Asked { at_ms, busy: 0 };
                    (news, format!("Ctrl C went to {who}."))
                }
            };
            if closes {
                self.now.update(|now| {
                    if let Now::Measured(loads) = now {
                        loads.retain(|load| session(&load.owner) != Some(&id));
                    }
                });
            }
            self.news.update(|all| _ = all.insert(id, news));
            world.say(said, None);
        });
    }
}

async fn press_ctrl_c(session_id: SessionId) -> Result<(), Refused> {
    let input = "\u{3}".into();
    let body = TerminalInput { session_id, input };
    live::post("/api/live/terminal/input", &body, None).await
}

async fn close(session_id: SessionId) -> Result<(), Refused> {
    let body = TerminalClose { session_id };
    live::post("/api/live/terminal/close", &body, None).await
}
