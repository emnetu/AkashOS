//! One change after the other, from the press to the disk, and back.
//!
//! A change shows at once, and saving follows. Only one request is on its way at a time, so
//! what someone chose last is also what is saved last. As long as they try one value after
//! the other at the same sentence it is one change, and "Undo" leads back to how it was
//! when they came.

use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

use akash_proto::{
    ChangeSetting, Deed, HistoryTarget, HistoryVersion, ItemId, PastChange, Setting, SettingName,
    WhyNot,
};
use leptos::{prelude::*, task::spawn_local};

use super::{
    bin::Bin,
    connect, sentences,
    undo::{self, Ahead, Which},
};
use crate::{
    live,
    world::{agents, answers, deeds::Said, state::World},
};

#[derive(Clone, Copy)]
pub struct Saving {
    world: World,
    waiting: StoredValue<VecDeque<Wish>, LocalStorage>,
    busy: StoredValue<bool>,
    writing: StoredValue<bool>,
    visit: StoredValue<Option<Rc<Visit>>, LocalStorage>,
    /// What the disk still has, where something else shows.
    unsaved: RwSignal<Vec<Setting>>,
    last_number: StoredValue<Option<SettingName>>,
    /// Goes up with every change that was saved or taken back.
    changes: RwSignal<u32>,
    /// What undoing would do, once someone began to ask for it.
    ahead: RwSignal<Option<Ahead>>,
}

/// Someone at one sentence, from the first value they tried to the last.
struct Visit {
    was: Setting,
    /// What the disk has, as far as is known here.
    saved: RefCell<Setting>,
    change: Cell<Option<u64>>,
}

enum Wish {
    Set { to: Setting, visit: Rc<Visit> },
    Undo(Which),
    Delete(ItemId),
    LookInBin,
    LookAhead,
}

/// A choice can be on screen while it still waits behind another setting.
/// Drop only the pending provider choices and recover the value before the first.
fn cancel_provider(queue: &mut VecDeque<Wish>) -> Option<Setting> {
    let mut before = None;
    queue.retain(|wish| match wish {
        Wish::Set {
            to: Setting::Provider(_),
            visit,
        } => {
            before.get_or_insert_with(|| visit.saved.borrow().clone());
            false
        }
        _ => true,
    });
    before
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
                writing: StoredValue::new(false),
                visit: StoredValue::new_local(None),
                unsaved: RwSignal::new(Vec::new()),
                last_number: StoredValue::new(None),
                changes: RwSignal::new(0),
                ahead: RwSignal::new(None),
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
        self.still_saved(name).is_some()
    }

    /// What it is again after a restart, if what shows couldn't be saved.
    pub fn still_saved(self, name: SettingName) -> Option<Setting> {
        self.unsaved
            .with(|all| all.iter().find(|saved| saved.name() == name).cloned())
    }

    /// The number that was changed last, which "more" goes on with.
    pub fn last_number(self) -> Option<SettingName> {
        self.last_number.get_value()
    }

    /// Whatever is changed from now on is a change of its own.
    pub fn leave(self) {
        self.visit.set_value(None);
    }

    pub fn cancel_provider(self) {
        if let Some(saved) = self.waiting.try_update_value(cancel_provider).flatten() {
            self.world
                .shell
                .settings
                .update(|settings| settings.set(saved));
        }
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
        if name == SettingName::Provider && super::sample_or_loading_now(self.world) {
            return self.world.trouble(super::NO_CONNECTIONS);
        }
        let now = self.now(name);
        if now == to && !untrack(|| self.is_unsaved(name)) {
            return;
        }
        let visit = self.visit.get_value();
        let visit = visit.filter(|visit| visit.was.name() == name);
        let visit = visit.unwrap_or_else(|| {
            Rc::new(Visit {
                was: now.clone(),
                saved: RefCell::new(now.clone()),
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
    pub fn undo(self, which: Which) {
        self.leave();
        self.soon(Wish::Undo(which));
    }

    pub fn delete(self, id: ItemId) {
        self.leave();
        self.soon(Wish::Delete(id));
    }

    pub fn look_in_bin(self) {
        self.soon(Wish::LookInBin);
    }

    pub fn look_ahead(self) {
        self.ahead.set(None);
        self.soon(Wish::LookAhead);
    }

    pub fn ahead(self) -> Option<Ahead> {
        self.ahead.get()
    }

    pub fn bin(self) -> Bin {
        Bin::of(self.world)
    }

    /// Whether something else was asked for since.
    pub fn is_waiting(self) -> bool {
        self.waiting.with_value(|waiting| !waiting.is_empty())
    }

    pub fn is_writing(self) -> bool {
        self.writing.get_value()
            || self.waiting.with_value(|queue| {
                queue
                    .iter()
                    .any(|wish| matches!(wish, Wish::Set { .. } | Wish::Delete(_)))
            })
    }

    /// Listens for the next change that was saved or taken back.
    pub fn follow(self) {
        self.changes.track();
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
                self.writing
                    .set_value(matches!(wish, Wish::Set { .. } | Wish::Delete(_)));
                match wish {
                    Wish::Set { to, visit } => self.save(to, &visit).await,
                    Wish::Undo(which) => {
                        let said = undo::take_back(self.world, self, which).await;
                        self.world.said.set(Some(said));
                    }
                    Wish::Delete(id) => {
                        let said = self.bin().take(id.clone()).await;
                        let said = self.after_deletion(&id, said).await;
                        self.world.said.set(Some(said));
                    }
                    Wish::LookInBin => {
                        // Without it, whatever is deleted from now on is known all the same.
                        let _ = self.bin().look().await;
                        continue;
                    }
                    Wish::LookAhead => {
                        self.ahead.set(Ahead::look().await.ok());
                        continue;
                    }
                }
                self.changes.update(|changes| *changes += 1);
            }
            self.writing.set_value(false);
            self.busy.set_value(false);
        });
    }

    /// Wait in the same queue so a slow reply can't overtake the next undo.
    pub async fn after_deletion(self, id: &ItemId, mut said: Said) -> Said {
        if !said.wrong && answers::refresh_kept(self.world, id).await.is_err() {
            said.text
                .push_str(" The kept answer couldn't be updated. Reopen the window to see it.");
        }
        said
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
        if name == SettingName::Provider && super::sample_or_loading_now(self.world) {
            // The choice showed immediately, but waited in line behind another change.
            let saved = visit.saved.borrow().clone();
            self.world
                .shell
                .settings
                .update(|settings| settings.set(saved));
            return;
        }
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
            let was = visit.saved.replace(to.clone());
            if let Setting::Provider(previous) = was
                && was != to
                && !connect::just_disconnected(self.world, previous)
            {
                // A setting already in the queue must get a newer History number.
                agents::undo_elsewhere_first(self.world, "Open Settings and choose who answers.")
                    .await;
            }
        }
        if self.is_changed_again(name) {
            return;
        }
        let late = untrack(|| self.is_unsaved(name));
        let now = to.sentence("now");
        match saved {
            Ok(change) => {
                self.unsaved
                    .update(|all| all.retain(|saved| saved.name() != name));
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
                    let saved = visit.saved.borrow().clone();
                    self.unsaved.update(|all| all.push(saved));
                }
                self.world.trouble(format!(
                    "{now}, but that couldn't be saved. After a restart it's as before."
                ));
            }
        }
    }

    /// What the service has since `change` took something back. Of the settings that is
    /// only the one it put back: any other may already be something else here.
    pub fn take_over(self, change: &PastChange, now: Option<HistoryVersion>) {
        self.bin().follow(self.world, change, now.as_ref());
        if let HistoryTarget::Memory { .. } = &change.target {
            crate::world::memory::follow(self.world);
        }
        let (HistoryTarget::Setting { setting }, Some(HistoryVersion::Settings { settings: now })) =
            (&change.target, now)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sample_day_cancels_queued_provider_choices_and_preserves_local_work() {
        let set = |was: Setting, to| Wish::Set {
            to,
            visit: Rc::new(Visit {
                saved: RefCell::new(was.clone()),
                was,
                change: Cell::new(None),
            }),
        };
        let local = Setting::Provider(None);
        let chosen = Setting::Provider(Some(akash_proto::ProviderId::Claude));
        let mut queue = VecDeque::from([
            set(chosen.clone(), local.clone()),
            set(Setting::TextSize(15), Setting::TextSize(16)),
            set(local, chosen.clone()),
            Wish::LookInBin,
        ]);
        assert_eq!(cancel_provider(&mut queue), Some(chosen));
        assert_eq!(cancel_provider(&mut queue), None);
        assert!(matches!(
            queue.pop_front(),
            Some(Wish::Set {
                to: Setting::TextSize(16),
                ..
            })
        ));
        assert!(matches!(queue.pop_front(), Some(Wish::LookInBin)));
        assert!(queue.is_empty());
    }
}
