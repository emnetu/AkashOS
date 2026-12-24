//! Opt-in memories from the person's words. Nothing observes activity or the screen.

mod candidate;
mod forget;
mod notice;
mod recall;
mod records;
mod seal;

use std::sync::{Arc, Mutex, MutexGuard};

use akash_fs::AkashFs;
use akash_kernel::SharedKernel;
use akash_proto::MemoryConsent;
use seal::Book;

pub use candidate::Candidate;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Storage(#[from] akash_fs::FsError),
    #[error(transparent)]
    Kernel(#[from] akash_kernel::KernelError),
    #[error("AkashOS couldn't open your memories with this machine's key.")]
    Locked,
    #[error("AkashOS couldn't finish saving your memories. Restart before trying again.")]
    Interrupted,
    #[error("Memory is off, so I didn't save anything.")]
    Off,
    #[error("That looks like a password or a key, so I won't remember it.")]
    Secret,
    #[error(
        "Use one plain line of at most 280 characters, with a valid scope and up to eight connections."
    )]
    Invalid,
    #[error("That isn't a valid AkashOS memory file.")]
    InvalidFile,
    #[error("Use a short, plain question with a valid project and up to eight connections.")]
    InvalidQuestion,
    #[error("That memory has already expired.")]
    Expired,
    #[error("That memory already exists. Correct it instead.")]
    Exists,
    #[error("That memory is already something you said.")]
    NotAGuess,
    #[error("That memory is no longer here.")]
    Missing,
    #[error("Your memories have changed. Check what you want to forget again.")]
    Changed,
    #[error("There's room for 4,096 memories, including those you can still bring back.")]
    Full,
}

pub type Result<T> = std::result::Result<T, Error>;

/// One per store. The book never carries a second copy of the sentences.
pub struct Memories {
    fs: Arc<AkashFs>,
    kernel: SharedKernel,
    book: Mutex<Book>,
}

impl Memories {
    pub fn open(fs: Arc<AkashFs>, kernel: SharedKernel) -> Result<Self> {
        let (book, rotating) = Book::open(&fs, &*kernel)?;
        let store = Self {
            fs,
            kernel,
            book: Mutex::new(book),
        };
        {
            let mut book = store.lock()?;
            store.retire_keys(&mut book)?;
            if rotating {
                store.write(&book, None)?;
            }
        }
        Ok(store)
    }

    pub fn consent(&self) -> Result<MemoryConsent> {
        Ok(self.lock()?.consent)
    }

    pub fn set_consent(&self, mut consent: MemoryConsent) -> Result<()> {
        let mut book = self.lock()?;
        if !consent.enabled {
            consent.automatic = book.consent.automatic;
        }
        if book.consent != consent {
            book.consent = consent;
            self.save(&mut book)?;
        }
        Ok(())
    }

    /// For an offline key change, never an HTTP request. After this succeeds the
    /// owner can switch the kernel key. Reopening with either key after a power
    /// cut keeps only that wrapping, without rewriting even the undo revisions.
    pub fn prepare_key_change(self, next: &[u8; 32]) -> Result<()> {
        let book = self.lock()?;
        if book.consent.enabled || !book.empty() {
            self.write(&book, Some(next))?;
        }
        Ok(())
    }

    fn lock(&self) -> Result<MutexGuard<'_, Book>> {
        let mut book = self.book.lock().map_err(|_| Error::Interrupted)?;
        if book.interrupted {
            return Err(Error::Interrupted);
        }
        self.finish_forgetting(&mut book)?;
        Ok(book)
    }

    fn enabled(&self) -> Result<MutexGuard<'_, Book>> {
        let book = self.lock()?;
        if !book.consent.enabled {
            return Err(Error::Off);
        }
        Ok(book)
    }

    fn save(&self, book: &mut Book) -> Result<()> {
        // After an I/O error either side may have reached the disk.
        book.interrupted = true;
        self.write(book, None)?;
        book.interrupted = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use akash_fs::LOGINS;
    use akash_kernel::{Kernel, MemoryKernel};
    use akash_proto::{Actor, MemoryScope, MemorySource, PlaceId, Remember, UndoOutcome};

    use super::*;

    pub(super) fn on() -> (Arc<MemoryKernel>, Memories) {
        let kernel = Arc::new(MemoryKernel::new(6000).unwrap());
        let fs = Arc::new(AkashFs::open(kernel.clone()).unwrap());
        let store = Memories::open(fs, kernel.clone()).unwrap();
        store
            .set_consent(MemoryConsent {
                enabled: true,
                automatic: true,
            })
            .unwrap();
        (kernel, store)
    }

    pub(super) fn fact(sentence: &str) -> Remember {
        Remember {
            sentence: sentence.into(),
            scope: MemoryScope::Everywhere,
            related: vec![],
            expires_ms: None,
        }
    }

    #[test]
    fn a_key_in_the_sentence_is_refused_without_echo_or_history() {
        let kernel = Arc::new(MemoryKernel::new(0).unwrap());
        let fs = Arc::new(AkashFs::open(kernel.clone()).unwrap());
        let store = Memories::open(fs.clone(), kernel).unwrap();
        let request = || store.remember(fact("The API key is [redacted]."));
        assert!(matches!(request(), Err(Error::Off)));
        assert!(fs.records(LOGINS).unwrap().is_empty());
        store
            .set_consent(MemoryConsent {
                enabled: true,
                automatic: false,
            })
            .unwrap();
        assert!(matches!(request(), Err(Error::Secret)));
        assert!(fs.newest_undoable().unwrap().is_none());
        assert!(store.export().unwrap().is_empty());
        let saved = store.remember(fact("Use ink for labels.")).unwrap();
        assert_eq!(saved.message, "Remembered: Use ink for labels.");
        assert!(store.export().unwrap() == [saved.memory]);
    }

    #[test]
    fn nothing_written_without_a_yes_and_consent_survives_restart() {
        let kernel = Arc::new(MemoryKernel::new(0).unwrap());
        let fs = Arc::new(AkashFs::open(kernel.clone()).unwrap());
        let open = || Memories::open(fs.clone(), kernel.clone()).unwrap();
        let set = |enabled| {
            open()
                .set_consent(MemoryConsent {
                    enabled,
                    automatic: false,
                })
                .unwrap()
        };
        assert!(!open().consent().unwrap().enabled);
        set(false);
        assert!(fs.records(LOGINS).unwrap().is_empty());
        set(true);
        assert!(open().consent().unwrap().enabled);
        assert!(!open().consent().unwrap().automatic);
        open()
            .set_consent(MemoryConsent {
                enabled: true,
                automatic: true,
            })
            .unwrap();
        open().remember(fact("Use blue labels.")).unwrap();
        assert!(open().consent().unwrap().notices());
        set(false);
        let paused = open().consent().unwrap();
        assert!(paused.automatic && !paused.notices());
    }

    #[test]
    fn an_import_keeps_the_facts_dates_ids_and_guesses_but_cannot_claim_typed_words() {
        let (_, from) = on();
        let mut guess = fact("The labels might need waterproof ink.");
        guess.scope = MemoryScope::Project(PlaceId("canal".into()));
        guess.related = vec!["note-ink".into()];
        guess.expires_ms = Some(9000);
        let noticed = MemorySource::Noticed {
            words: guess.sentence.clone(),
        };
        from.create(&mut from.enabled().unwrap(), guess, noticed)
            .unwrap();
        assert!(from.fs.newest_undoable().unwrap().is_none());
        from.remember(fact("Keep the spare pens.")).unwrap();
        let file = serde_json::to_vec(&from.export().unwrap()).unwrap();
        let (_, to) = on();
        let mut bad = from.export().unwrap();
        bad[1].fact.sentence = "Password: [omitted]".into();
        assert!(matches!(to.import(bad), Err(Error::Secret)));
        assert!(to.export().unwrap().is_empty());
        let imported = to.import(serde_json::from_slice(&file).unwrap()).unwrap();
        let guess = imported.iter().find(|r| r.memory.source.guessed()).unwrap();
        let mut expected = from.export().unwrap();
        for entry in &mut expected {
            entry.source = MemorySource::Import {
                guessed: matches!(entry.source, MemorySource::Noticed { .. }),
            };
        }
        let automatic = akash_proto::HistoryQuery {
            by: Some(akash_proto::Who::AkashOs),
            ..Default::default()
        };
        assert_eq!(from.fs.history(&automatic).unwrap().entries.len(), 1);
        assert!(to.fs.history(&automatic).unwrap().entries.is_empty());
        assert!(to.export().unwrap() == expected);
        assert!(matches!(
            to.import(from.export().unwrap()),
            Err(Error::Exists)
        ));
        let id = &guess.memory.id;
        let yes = to.confirm_guess(id).unwrap();
        assert!(matches!(
            yes.memory.source,
            MemorySource::Import { guessed: false }
        ));
        assert!(yes.memory.id == *id && yes.memory.fact == guess.memory.fact);
        assert!(matches!(to.confirm_guess(id), Err(Error::NotAGuess)));
        to.fs.by(Actor::Person).undo(yes.undo).unwrap().unwrap();
        assert!(to.export().unwrap() == expected);
    }

    #[test]
    fn preview_compares_with_the_same_project_and_a_late_conflict_stops_the_whole_import() {
        use akash_proto::MemoryImport::{Conflict, Existing, New};

        let (_, here) = on();
        let (_, there) = on();
        let saved = here.remember(fact("I prefer blue labels.")).unwrap().memory;
        let entry = |text| there.remember(fact(text)).unwrap().memory;
        let mut changed = saved.clone();
        changed.fact.sentence = "Use a pencil.".into();
        let mut elsewhere = entry("I prefer green labels.");
        elsewhere.fact.scope = MemoryScope::Project(PlaceId("lake".into()));
        let file = [
            entry("I prefer  BLUE labels"),
            changed,
            entry("I prefer green labels."),
            elsewhere.clone(),
            entry("My paper is white."),
        ];
        let conflict = Conflict {
            current: saved.fact.clone(),
        };
        let before = here.fs.records(LOGINS).unwrap();
        assert!(
            here.preview_import(&file).unwrap() == [Existing, conflict.clone(), conflict, New, New]
        );
        assert!(here.fs.records(LOGINS).unwrap() == before);
        assert!(here.export().unwrap() == [saved]);
        here.remember(fact("My paper is grey.")).unwrap();
        assert!(matches!(
            here.import(file[3..].to_vec()),
            Err(Error::Exists)
        ));
        assert_eq!(here.export().unwrap().len(), 2);
        assert!(here.import(vec![elsewhere]).is_ok());
    }

    #[test]
    fn a_sealing_key_change_interrupted_in_the_middle_preserves_corrections_and_undo() {
        let (old, store) = on();
        let first = store.remember(fact("Meet on Monday.")).unwrap();
        let last = store
            .correct(first.memory.id.clone(), fact("Meet on Friday."))
            .unwrap();
        assert!(store.export().unwrap() == [last.memory.clone()]);
        let new = Arc::new(MemoryKernel::new(old.now_ms()).unwrap());
        store
            .prepare_key_change(&new.sealing_key().unwrap())
            .unwrap();
        // The power fails between preparing both wrappings and retiring the old
        // one. On either side of the kernel switch the same disk must work.
        for (current, other) in [(&old, &new), (&new, &old)] {
            let disk = Arc::new(old.after_power_cut(7));
            let fs = Arc::new(AkashFs::open(disk).unwrap());
            let store = Memories::open(fs.clone(), current.clone()).unwrap();
            assert!(store.export().unwrap() == std::slice::from_ref(&last.memory));
            let undo = fs.by(Actor::Person).undo(last.undo).unwrap();
            assert!(matches!(undo, Some(UndoOutcome::Done { .. })));
            assert!(store.export().unwrap() == std::slice::from_ref(&first.memory));
            drop(store);
            assert!(matches!(
                Memories::open(fs, other.clone()),
                Err(Error::Locked)
            ));
        }
    }
}
