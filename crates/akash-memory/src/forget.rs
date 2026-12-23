use akash_fs::LOGINS;
use akash_proto::{Forget, MemoryId};
use sha2::{Digest, Sha256};

use crate::{
    Error, Memories, Result,
    seal::{Book, SLOT},
};

impl Memories {
    /// The answer goes along with the question. Nothing is removed yet.
    pub fn preview_forget(&self, target: &Forget) -> Result<String> {
        let book = self.lock()?;
        Ok(self.preview(&book, target)?.1)
    }

    pub fn forget(&self, target: &Forget, seen: &str) -> Result<()> {
        let mut book = self.lock()?;
        let (ids, now) = self.preview(&book, target)?;
        if seen != now {
            return Err(Error::Changed);
        }
        self.erase(&mut book, ids)
    }

    pub(super) fn erase(&self, book: &mut Book, ids: Vec<MemoryId>) -> Result<()> {
        self.erase_keys(book, ids)?;
        self.finish_forgetting(book)
    }

    // A cut between preparing keys and saving a batch can leave just its
    // keys. An undone save also stops needing its key once it leaves the bin.
    pub(super) fn retire_keys(&self, book: &mut Book) -> Result<()> {
        let retained = self.fs.retained_memory_ids()?;
        if retained.iter().any(|id| !book.keys.contains_key(id)) {
            return Err(Error::Locked);
        }
        let stale: Vec<_> = book
            .keys
            .keys()
            .filter(|id| !retained.contains(id))
            .cloned()
            .collect();
        if !stale.is_empty() {
            self.erase(book, stale)?;
        }
        Ok(())
    }

    fn preview(&self, book: &Book, target: &Forget) -> Result<(Vec<MemoryId>, String)> {
        let includes = |id: &MemoryId| match target {
            Forget::All => true,
            Forget::One(only) => id == only,
        };
        let ids: Vec<_> = book
            .keys
            .keys()
            .filter(|id| includes(id))
            .cloned()
            .collect();
        if ids.is_empty() {
            return Err(Error::Missing);
        }
        // Bind the confirmation to its scope, the key book (even undone saves)
        // and the exact sealed revisions. No fingerprint of the words.
        let mut hash = Sha256::new();
        hash.update(serde_json::to_vec(target).map_err(|_| Error::Invalid)?);
        hash.update(self.fs.record(LOGINS, SLOT)?.ok_or(Error::Locked)?);
        for (id, bytes) in self.fs.sealed_memories()? {
            if includes(&id) {
                hash.update(Sha256::digest(bytes));
            }
        }
        Ok((ids, format!("{:x}", hash.finalize())))
    }

    // Commit point: after this write even the old revisions can no longer be
    // opened. The list of ids lets the next start finish removing their rows.
    fn erase_keys(&self, book: &mut Book, ids: Vec<MemoryId>) -> Result<()> {
        for id in &ids {
            book.keys.remove(id);
        }
        book.erasing = ids;
        self.save(book)
    }

    pub(super) fn finish_forgetting(&self, book: &mut Book) -> Result<()> {
        if !book.erasing.is_empty() {
            self.fs.forget_memories(&book.erasing)?;
            book.erasing.clear();
            self.save(book)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use akash_fs::AkashFs;
    use akash_kernel::{Kernel, MemoryKernel};
    use akash_proto::{Actor, HistoryQuery, MemoryConsent};

    use super::*;
    use crate::tests::{fact, on};

    #[test]
    fn an_interrupted_import_can_be_retried_but_an_undoable_save_keeps_its_key() {
        let (kernel, store) = on();
        let one = store.remember(fact("Bring the map.")).unwrap();
        let two = store.remember(fact("Bring the compass.")).unwrap();
        let undo = store.fs.by(Actor::Person).undo(two.undo).unwrap().unwrap();
        let akash_proto::UndoOutcome::Done { change, .. } = undo else {
            panic!()
        };
        // The state just before a new import lands: one key, no matching rows.
        store
            .fs
            .forget_memories(std::slice::from_ref(&one.memory.id))
            .unwrap();
        let disk = Arc::new(kernel.after_power_cut(9));
        let fs = Arc::new(AkashFs::open(disk.clone()).unwrap());
        let reopened = Memories::open(fs.clone(), disk).unwrap();
        reopened.import(vec![one.memory]).unwrap();
        assert!(matches!(
            reopened.import(vec![two.memory.clone()]),
            Err(Error::Exists)
        ));
        fs.by(Actor::Person).undo(change.seq).unwrap().unwrap();
        assert!(reopened.export().unwrap().contains(&two.memory));
    }

    #[test]
    fn an_old_but_current_memory_keeps_its_key_after_history_retention() {
        let (kernel, store) = on();
        let one = store.remember(fact("Use the compass.")).unwrap();
        let two = store.remember(fact("Bring the map.")).unwrap();
        store.fs.by(Actor::Person).undo(two.undo).unwrap().unwrap();
        kernel.set_now_ms(kernel.now_ms() + akash_proto::HISTORY_DAYS * 86_400_000);
        let disk = Arc::new(kernel.after_power_cut(1));
        let fs = Arc::new(AkashFs::open(disk.clone()).unwrap());
        let reopened = Memories::open(fs, disk).unwrap();
        assert!(reopened.export().unwrap() == [one.memory]);
        reopened.import(vec![two.memory]).unwrap();
    }

    #[test]
    fn expiry_does_not_come_back_through_history_or_a_clock_correction() {
        let (kernel, store) = on();
        let mut temp = fact("Bring a desk-sized map.");
        temp.expires_ms = Some(kernel.now_ms() + 1);
        let receipt = store.remember(temp).unwrap();
        assert_eq!(store.export().unwrap().len(), 1);
        kernel.set_now_ms(kernel.now_ms() + 1);
        assert!(store.export().unwrap().is_empty());
        kernel.set_now_ms(kernel.now_ms() - 1);
        assert!(store.export().unwrap().is_empty());
        assert!(
            store
                .fs
                .by(Actor::Person)
                .undo(receipt.undo)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn only_the_exact_memories_confirmed_can_be_forgotten_even_when_off() {
        let (_, store) = on();
        let first = store.remember(fact("Meet on Monday.")).unwrap();
        let target = Forget::One(first.memory.id.clone());
        let old = store.preview_forget(&target).unwrap();
        store
            .correct(first.memory.id, fact("Meet on Friday."))
            .unwrap();
        assert!(matches!(store.forget(&target, &old), Err(Error::Changed)));
        store.set_consent(MemoryConsent { enabled: false }).unwrap();
        let seen = store.preview_forget(&target).unwrap();
        assert!(matches!(
            store.forget(&Forget::All, &seen),
            Err(Error::Changed)
        ));
        store.forget(&target, &seen).unwrap();
        assert!(store.export().unwrap().is_empty());
        assert!(store.fs.newest_undoable().unwrap().is_none());
        assert!(store.fs.records(LOGINS).unwrap().is_empty());
    }

    fn absent(disk: &MemoryKernel, needles: &[&[u8]]) {
        for name in ["akash", "logins"] {
            let file = disk.volume(name).unwrap();
            let mut bytes = vec![0; file.len().unwrap() as usize];
            file.read_at(0, &mut bytes).unwrap();
            for needle in needles {
                assert!(!bytes.windows(needle.len()).any(|w| w == *needle), "{name}");
            }
        }
    }

    #[test]
    fn forgotten_text_is_in_no_data_file_even_after_a_crash_while_forgetting() {
        let (kernel, store) = on();
        let first = "Bring the blue satchel.";
        let second = "Bring the green satchel.";
        let saved = store.remember(fact(first)).unwrap();
        let id = saved.memory.id;
        let change = store.correct(id.clone(), fact(second)).unwrap();
        let old_keys = store.fs.record(LOGINS, SLOT).unwrap().unwrap();
        // Cut the power after key erasure but before the database transaction.
        let mut book = store.lock().unwrap();
        store.erase_keys(&mut book, vec![id]).unwrap();
        let disk = Arc::new(kernel.after_power_cut(2));
        let needles = [first.as_bytes(), second.as_bytes(), old_keys.as_slice()];
        absent(&disk, &needles);
        let fs = Arc::new(AkashFs::open(disk.clone()).unwrap());
        assert!(fs.newest_undoable().unwrap().is_some());
        let reopened = Memories::open(fs.clone(), disk.clone()).unwrap();
        assert!(reopened.export().unwrap().is_empty());
        for bin in [true, false] {
            let query = HistoryQuery {
                bin,
                ..Default::default()
            };
            assert!(fs.history(&query).unwrap().entries.is_empty());
        }
        for seq in [saved.undo, change.undo] {
            assert!(fs.by(Actor::Person).undo(seq).unwrap().is_none());
        }
        absent(&disk.after_power_cut(3), &needles);
    }
}
