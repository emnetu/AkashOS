//! What is in the bin, for whoever shows an item: that it was deleted, until when it can
//! come back, and what it is once it has.
//!
//! The window asks for the whole bin once. Afterwards it follows what is deleted and put
//! back here, in the same order as every other change ([super::saving]).

use std::collections::HashMap;

use akash_proto::{
    Deed, History, HistoryEntry, HistoryTarget, HistoryVersion, Item, ItemId, PastChange,
};
use leptos::prelude::*;

use super::past;
use crate::{
    live::{self, Refused},
    world::{deeds::Said, state::World},
};

#[derive(Clone, Copy)]
pub struct Bin {
    /// Everything in it, with the change that deleted it. Undoing that brings it back.
    pub items: RwSignal<HashMap<ItemId, PastChange>>,
    /// Whether the service has said what is in it.
    pub is_known: RwSignal<bool>,
    /// The last item that a way back has changed, as it is now.
    pub put_back: RwSignal<Option<Item>>,
    asked: StoredValue<bool>,
}

impl Bin {
    pub fn of(world: World) -> Self {
        world.lasting(|| {
            use_context::<Self>().unwrap_or_else(|| {
                let bin = Self {
                    items: RwSignal::new(HashMap::new()),
                    is_known: RwSignal::new(false),
                    put_back: RwSignal::new(None),
                    asked: StoredValue::new(false),
                };
                provide_context(bin);
                bin
            })
        })
    }

    /// Whether nobody has asked yet what is in it. True only once.
    pub fn is_new(self) -> bool {
        !self
            .asked
            .try_update_value(|asked| std::mem::replace(asked, true))
            .unwrap_or(true)
    }

    /// Everything the service has in it.
    pub async fn look(self) -> Result<(), Refused> {
        let mut items = HashMap::new();
        let mut before = None::<u64>;
        loop {
            let older = before.map_or(String::new(), |seq| format!("&before={seq}"));
            let path = format!("/api/history?bin=true&limit=200{older}");
            let page = live::get::<History>(&path).await?;
            for HistoryEntry::Change(change) in page.entries {
                if let HistoryTarget::Item { id, .. } = &change.target {
                    items.insert(id.clone(), change);
                }
            }
            if page.next.is_none() {
                break;
            }
            before = page.next;
        }
        if self.items.with_untracked(|known| *known != items) {
            self.items.set(items);
        }
        self.is_known.set(true);
        Ok(())
    }

    /// Puts something into it, and says so.
    pub async fn take(self, id: ItemId) -> Said {
        match live::delete(&id).await {
            Ok(change) => {
                let said = Said {
                    text: past::closed(&change.sentence),
                    undo: Some(Deed::Undo {
                        change: Some(change.seq),
                    }),
                    ..Said::default()
                };
                self.items.update(|items| {
                    items.insert(id, change);
                });
                said
            }
            Err(refused) => {
                let again = refused.status != Some(404);
                let again = again.then(|| ("Try again".into(), Deed::Delete { id }));
                Said {
                    text: refused.message,
                    more: again.into_iter().collect(),
                    wrong: true,
                    ..Said::default()
                }
            }
        }
    }

    /// The change that deleted it, if it can still come back.
    pub fn deletion(self, id: &ItemId) -> Option<u64> {
        self.items
            .with_untracked(|items| items.get(id).map(|change| change.seq))
    }

    /// What was deleted last, of everything that is still in it.
    pub fn newest(self) -> Option<PastChange> {
        self.items.with(|items| {
            let newest = items.values().max_by_key(|change| change.seq);
            newest.cloned()
        })
    }

    /// `change` took something back, and `now` is what is there since.
    pub fn follow(self, change: &PastChange, now: Option<&HistoryVersion>) {
        let HistoryTarget::Item { id, .. } = &change.target else {
            return;
        };
        if let Some(HistoryVersion::Item { item }) = now {
            if self.deletion(id).is_some() {
                self.items.update(|items| {
                    items.remove(id);
                });
            }
            self.put_back.set(Some(item.clone()));
        } else {
            self.items.update(|items| {
                items.insert(id.clone(), change.clone());
            });
        }
    }
}
