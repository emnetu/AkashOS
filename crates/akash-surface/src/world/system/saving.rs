//! One setting after the other, from the press to the disk.
//!
//! A change shows at once, and saving follows. Only one request is on its way at a time, so
//! what someone chose last is also what is saved last. As long as they try one value after
//! the other at the same sentence it is one change, and "Undo" leads back to how it was
//! when they came.

use std::{cell::Cell, collections::VecDeque, rc::Rc};

use akash_proto::{
    ChangeSetting, Deed, HistoryTarget, HistoryVersion, PastChange, Setting, SettingName,
    UndoOutcome, WhyNot,
};
use leptos::{prelude::*, task::spawn_local};

use super::sentences;
use crate::{
    live,
    world::{deeds::Said, state::World},
};

#[derive(Clone, Copy)]
pub struct Saving {
    world: World,
    waiting: StoredValue<VecDeque<Wish>, LocalStorage>,
    busy: StoredValue<bool>,
    visit: StoredValue<Option<Rc<Visit>>, LocalStorage>,
    /// These show, but the disk still has them as they were.
    unsaved: RwSignal<Vec<SettingName>>,
    last_number: StoredValue<Option<SettingName>>,
}

/// Someone at one sentence, from the first value they tried to the last.
struct Visit {
    was: Setting,
    change: Cell<Option<u64>>,
}

enum Wish {
    Set { to: Setting, visit: Rc<Visit> },
    Undo { change: u64 },
}

impl Saving {
    pub fn of(world: World) -> Self {
        world.lasting(|| {
            if let Some(saving) = use_context::<Self>() {
                return saving;
            }
            let saving = Self {
                world,
                waiting: StoredValue::new_local(VecDeque::new()),
                busy: StoredValue::new(false),
                visit: StoredValue::new_local(None),
                unsaved: RwSignal::new(Vec::new()),
                last_number: StoredValue::new(None),
            };
            provide_context(saving);
            saving
        })
    }

    fn now(self, name: SettingName) -> Setting {
        let settings = self.world.shell.settings;
        settings.with_untracked(|settings| settings.get(name))
    }

    pub fn is_unsaved(self, name: SettingName) -> bool {
        self.unsaved.with(|unsaved| unsaved.contains(&name))
    }

    /// The number that was changed last, which "more" goes on with.
    pub fn last_number(self) -> Option<SettingName> {
        self.last_number.get_value()
    }

    /// Whatever is changed from now on is a change of its own.
    pub fn leave(self) {
        self.visit.set_value(None);
    }

    /// Someone said what they want, instead of trying it at its sentence.
    pub fn wish(self, to: Setting) {
        let name = to.name();
        if let Some(what) = sentences::missing(name) {
            return self.world.run(Deed::NotPossible {
                what: what.into(),
                why: WhyNot::Yet,
            });
        }
        if !to.usable() {
            return self.world.trouble(sentences::range(name));
        }
        if self.now(name) == to && !untrack(|| self.is_unsaved(name)) {
            return self.world.say(format!("{}.", to.sentence("already")), None);
        }
        self.leave();
        self.change(to);
    }

    /// Changes it where its effect shows, and then on the disk.
    pub fn change(self, to: Setting) {
        let name = to.name();
        let now = self.now(name);
        if now == to && !untrack(|| self.is_unsaved(name)) {
            return;
        }
        let visit = self.visit.get_value();
        let visit = visit.filter(|visit| visit.was.name() == name);
        let visit = visit.unwrap_or_else(|| {
            Rc::new(Visit {
                was: now.clone(),
                change: Cell::new(None),
            })
        });
        self.visit.set_value(Some(visit.clone()));
        if sentences::is_number(name) {
            self.last_number.set_value(Some(name));
        }
        if now != to {
            let settings = self.world.shell.settings;
            settings.update(|settings| settings.set(to.clone()));
        }
        self.soon(Wish::Set { to, visit });
    }

    /// Takes a change back, once everything before it is saved.
    pub fn undo(self, change: u64) {
        self.leave();
        self.soon(Wish::Undo { change });
    }

    fn soon(self, wish: Wish) {
        self.waiting.update_value(|waiting| {
            // Of several values tried quickly, only the last has to be saved.
            if let Some(Wish::Set { visit: last, .. }) = waiting.back()
                && let Wish::Set { visit, .. } = &wish
                && Rc::ptr_eq(last, visit)
            {
                waiting.pop_back();
            }
            waiting.push_back(wish);
        });
        if self.busy.get_value() {
            return;
        }
        self.busy.set_value(true);
        spawn_local(async move {
            while let Some(wish) = self.next() {
                match wish {
                    Wish::Set { to, visit } => self.save(to, &visit).await,
                    Wish::Undo { change } => self.take_back(change).await,
                }
            }
            self.busy.set_value(false);
        });
    }

    fn next(self) -> Option<Wish> {
        let next = self.waiting.try_update_value(VecDeque::pop_front);
        next.flatten()
    }

    /// Whether the same setting is already something else again.
    fn is_changed_again(self, name: SettingName) -> bool {
        self.waiting.with_value(|waiting| {
            waiting
                .iter()
                .any(|wish| matches!(wish, Wish::Set { to, .. } if to.name() == name))
        })
    }

    async fn save(self, to: Setting, visit: &Visit) {
        let name = to.name();
        if live::preview() {
            let back = to == visit.was;
            let text = match back {
                true => to.as_before(),
                false => to.changed_from(&visit.was),
            };
            let undo = Deed::Set {
                to: visit.was.clone(),
                was: to,
            };
            return self.world.say(format!("{text}."), (!back).then_some(undo));
        }
        let change = ChangeSetting {
            to: to.clone(),
            continues: visit.change.get(),
        };
        let saved = live::post::<Option<PastChange>>("/api/setting", &change, None).await;
        if let Ok(change) = &saved {
            visit.change.set(change.as_ref().map(|change| change.seq));
        }
        if self.is_changed_again(name) {
            return;
        }
        let late = self.unsaved.with_untracked(|names| names.contains(&name));
        let now = to.sentence("now");
        match saved {
            Ok(change) => {
                self.unsaved
                    .update(|names| names.retain(|other| *other != name));
                let text = match &change {
                    _ if late => "Saved".into(),
                    Some(change) => change.sentence.clone(),
                    None if to == visit.was => to.as_before(),
                    None => now,
                };
                let undo = change.map(|change| Deed::Undo {
                    change: Some(change.seq),
                });
                self.world.say(format!("{text}."), undo);
            }
            Err(_) => {
                if !late {
                    self.unsaved.update(|names| names.push(name));
                }
                self.world.trouble(format!(
                    "{now}, but that couldn't be saved. After a restart it's as before."
                ));
            }
        }
    }

    async fn take_back(self, change: u64) {
        let path = format!("/api/history/{change}/undo");
        let said = match live::post::<UndoOutcome>(&path, &(), None).await {
            Ok(UndoOutcome::Done { change, now, .. }) => {
                self.take_over(&change.target, now);
                Said {
                    text: format!("{}.", change.sentence),
                    ..Said::default()
                }
            }
            Ok(UndoOutcome::ChangedSince { now, before }) => {
                let same = now == before;
                Said {
                    text: match same {
                        true => "Nothing is left of this change.".into(),
                        false => "That was changed again later, so it stays.".into(),
                    },
                    wrong: !same,
                    ..Said::default()
                }
            }
            Err(refused) => Said {
                undo: (refused.status != Some(404)).then_some(Deed::Undo {
                    change: Some(change),
                }),
                text: refused.message,
                wrong: true,
                ..Said::default()
            },
        };
        self.world.said.set(Some(said));
    }

    /// What the service has now, for the one setting that it put back. Any other may
    /// already be something else here.
    fn take_over(self, target: &HistoryTarget, now: Option<HistoryVersion>) {
        let (HistoryTarget::Setting { setting }, Some(HistoryVersion::Settings { settings: now })) =
            (target, now)
        else {
            return;
        };
        let mut names = SettingName::ALL.into_iter();
        if let Some(name) = names.find(|name| name.recorded() == Some(*setting)) {
            let settings = self.world.shell.settings;
            settings.update(|settings| settings.set(now.get(name)));
        }
    }
}
