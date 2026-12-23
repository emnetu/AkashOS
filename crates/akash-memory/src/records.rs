use std::collections::{BTreeMap, BTreeSet};

use akash_proto::{
    Actor, ItemId, Memory, MemoryId, MemoryImport, MemorySource, PlaceId, Remember, Remembered,
};
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

use crate::{
    Error, Memories, Result,
    candidate::normalized,
    notice::topic,
    seal::{self, Book},
};

// Even a full export fits back through the service's 16 MiB import limit.
const LIMIT: usize = 4096;

impl Memories {
    pub fn remember(&self, fact: Remember) -> Result<Remembered> {
        let mut book = self.enabled()?;
        self.create(&mut book, fact, MemorySource::RememberThis)
    }

    pub fn confirm_guess(&self, id: &MemoryId) -> Result<Remembered> {
        let mut book = self.enabled()?;
        let mut memory = self.existing(&mut book, id)?;
        memory.source = match memory.source {
            MemorySource::Noticed { .. } => MemorySource::ConfirmedGuess,
            MemorySource::Import { guessed: true } => MemorySource::Import { guessed: false },
            _ => return Err(Error::NotAGuess),
        };
        self.replace(&mut book, memory)
    }

    pub(super) fn create(
        &self,
        book: &mut Book,
        fact: Remember,
        source: MemorySource,
    ) -> Result<Remembered> {
        let mut random = [0; 16];
        self.kernel.fill_random(&mut random)?;
        let id = MemoryId(format!("{:032x}", u128::from_be_bytes(random)));
        let memory = Memory {
            id,
            at_ms: self.kernel.now_ms(),
            source,
            fact,
        };
        let by = author(&memory);
        let mut saved = self.insert(book, vec![memory], by)?;
        Ok(saved.remove(0))
    }

    /// Only the current version can be corrected. An undo can still bring back
    /// the old version, which is sealed under this same memory's key.
    pub fn correct(&self, id: MemoryId, fact: Remember) -> Result<Remembered> {
        let mut book = self.enabled()?;
        let mut memory = self.existing(&mut book, &id)?;
        memory.source = MemorySource::Correction;
        memory.fact = fact;
        self.replace(&mut book, memory)
    }

    fn existing(&self, book: &mut Book, id: &MemoryId) -> Result<Memory> {
        self.read(book)?
            .into_iter()
            .find(|m| m.id == *id)
            .ok_or(Error::Missing)
    }

    pub(super) fn replace(&self, book: &mut Book, mut memory: Memory) -> Result<Remembered> {
        memory.at_ms = self.kernel.now_ms();
        let key = book.keys.get(&memory.id).ok_or(Error::Missing)?;
        let revision = self.revision(&memory, key)?;
        let undo = self.fs.save_memories(author(&memory), &[revision])?[0];
        Ok(receipt((memory, undo)))
    }

    pub fn preview_import(&self, file: &[Memory]) -> Result<Vec<MemoryImport>> {
        let book = self.enabled()?;
        self.compare(&book, file)
    }

    fn compare(&self, book: &Book, file: &[Memory]) -> Result<Vec<MemoryImport>> {
        if file.len() > LIMIT {
            return Err(Error::Full);
        }
        let now = self.kernel.now_ms();
        let mut ids = BTreeSet::new();
        for entry in file {
            validate(entry, now).map_err(|error| match error {
                Error::Invalid => Error::InvalidFile,
                other => other,
            })?;
            if !ids.insert(&entry.id) {
                return Err(Error::InvalidFile);
            }
        }

        // A preview neither retires keys nor changes history. An undone memory
        // still reserves its id, but its old words must not appear here.
        let (here, _) = self.current(book)?;
        let retained = self.fs.retained_memory_ids()?;
        let words: Vec<_> = here.iter().map(|m| normalized(&m.fact.sentence)).collect();
        let mut originals = BTreeMap::new();
        let mut sentences = BTreeSet::new();
        let mut subjects = BTreeMap::new();
        for (m, line) in here.iter().zip(&words) {
            let scope = m.fact.scope.project();
            originals.insert(&m.id, (&m.fact, line));
            sentences.insert((scope, line.as_str()));
            if let Some(subject) = topic(line) {
                subjects.insert((scope, subject), &m.fact);
            }
        }
        let mut result = Vec::with_capacity(file.len());
        let mut new = 0;
        for entry in file {
            let line = normalized(&entry.fact.sentence);
            let scope = entry.fact.scope.project();
            result.push(if let Some(&(current, old)) = originals.get(&entry.id) {
                if current.scope == entry.fact.scope && old == &line {
                    MemoryImport::Existing
                } else {
                    MemoryImport::Conflict {
                        current: current.clone(),
                    }
                }
            } else if retained.contains(&entry.id) || sentences.contains(&(scope, line.as_str())) {
                MemoryImport::Existing
            } else if let Some(&current) = topic(&line).and_then(|key| subjects.get(&(scope, key)))
            {
                MemoryImport::Conflict {
                    current: current.clone(),
                }
            } else {
                new += 1;
                MemoryImport::New
            });
        }
        if retained.len() + new > LIMIT {
            return Err(Error::Full);
        }
        Ok(result)
    }

    /// Recheck under the write lock: a correction or save since the preview
    /// must not let an unexpected conflict through. Files cannot attest typing.
    pub fn import(&self, mut memories: Vec<Memory>) -> Result<Vec<Remembered>> {
        let mut book = self.enabled()?;
        if memories.is_empty() {
            return Ok(vec![]);
        }
        if self
            .compare(&book, &memories)?
            .iter()
            .any(|m| *m != MemoryImport::New)
        {
            return Err(Error::Exists);
        }
        for memory in &mut memories {
            memory.source = MemorySource::Import {
                guessed: memory.source.guessed(),
            };
        }
        self.insert(&mut book, memories, Actor::Person)
    }

    fn insert(&self, book: &mut Book, memories: Vec<Memory>, by: Actor) -> Result<Vec<Remembered>> {
        if book.keys.len() + memories.len() > LIMIT
            || memories.iter().any(|m| book.keys.contains_key(&m.id))
        {
            self.retire_keys(book)?;
        }
        if book.keys.len() + memories.len() > LIMIT {
            return Err(Error::Full);
        }
        let mut keys = BTreeMap::new();
        let mut revisions = Vec::with_capacity(memories.len());
        for memory in &memories {
            let id = &memory.id;
            if book.keys.contains_key(id) || keys.contains_key(id) {
                return Err(Error::Exists);
            }
            let mut key = Zeroizing::new([0; 32]);
            self.kernel.fill_random(&mut key[..])?;
            revisions.push(self.revision(memory, &key)?);
            keys.insert(id.clone(), key);
        }
        // No revision can reach the disk before its key. All the sentences and
        // their undo numbers then land in a single transaction.
        book.keys.extend(keys);
        self.save(book)?;
        let numbers = self.fs.save_memories(by, &revisions)?;
        Ok(memories.into_iter().zip(numbers).map(receipt).collect())
    }

    fn revision(&self, memory: &Memory, key: &[u8; 32]) -> Result<(MemoryId, Vec<u8>)> {
        validate(memory, self.kernel.now_ms())?;
        let bytes = Zeroizing::new(serde_json::to_vec(memory).map_err(|_| Error::Invalid)?);
        let sealed = seal::seal(&*self.kernel, key, &memory.id.0, &bytes)?;
        Ok((memory.id.clone(), sealed))
    }

    /// Explicitly reading one's own memories is separate from using them in answers.
    pub fn export(&self) -> Result<Vec<Memory>> {
        let mut book = self.lock()?;
        self.read(&mut book)
    }

    /// Resolve only when the window reads the event. The stream keeps no
    /// sentence that a correction, undo, expiry or forget could leave behind.
    pub fn current_receipt(&self, seq: u64) -> Result<Option<Remembered>> {
        let mut book = self.lock()?;
        if !book.consent.enabled {
            return Ok(None);
        }
        let Some((id, sealed)) = self.fs.current_memory(seq)? else {
            return Ok(None);
        };
        let memory = book.decode(&id, &sealed)?;
        if memory
            .fact
            .expires_ms
            .is_some_and(|end| end <= self.kernel.now_ms())
        {
            self.erase(&mut book, vec![id])?;
            return Ok(None);
        }
        Ok(Some(receipt((memory, seq))))
    }

    pub(super) fn read(&self, book: &mut Book) -> Result<Vec<Memory>> {
        let (out, expired) = self.current(book)?;
        if !expired.is_empty() {
            self.erase(book, expired)?;
        }
        Ok(out)
    }

    fn current(&self, book: &Book) -> Result<(Vec<Memory>, Vec<MemoryId>)> {
        let now = self.kernel.now_ms();
        let mut out = Vec::new();
        let mut expired = Vec::new();
        for (id, sealed) in self.fs.sealed_memories()? {
            let memory = book.decode(&id, &sealed)?;
            if memory.fact.expires_ms.is_none_or(|end| end > now) {
                out.push(memory);
            } else {
                expired.push(id);
            }
        }
        Ok((out, expired))
    }
}

impl Book {
    pub(super) fn decode(&self, id: &MemoryId, sealed: &[u8]) -> Result<Memory> {
        let key = self.keys.get(id).ok_or(Error::Locked)?;
        let bytes = seal::open(key, &id.0, sealed)?;
        let memory: Memory = serde_json::from_slice(&bytes).map_err(|_| Error::Locked)?;
        if memory.id != *id {
            return Err(Error::Locked);
        }
        Ok(memory)
    }
}

fn author(memory: &Memory) -> Actor {
    if matches!(memory.source, MemorySource::Noticed { .. }) {
        Actor::AkashOs
    } else {
        Actor::Person
    }
}

fn receipt((memory, undo): (Memory, u64)) -> Remembered {
    let message = format!("Remembered: {}", memory.fact.sentence);
    Remembered {
        memory,
        message,
        undo,
    }
}

fn validate(memory: &Memory, now: i64) -> Result<()> {
    let fact = &memory.fact;
    validate_fact(fact)?;
    if memory.id.0.len() != 32
        || !memory.id.0.bytes().all(|b| b.is_ascii_hexdigit())
        || matches!(&memory.source, MemorySource::Noticed { words } if words != &fact.sentence)
    {
        return Err(Error::Invalid);
    }
    if fact
        .expires_ms
        .is_some_and(|end| end <= now || end <= memory.at_ms)
    {
        return Err(Error::Expired);
    }
    Ok(())
}

pub(super) fn valid_context(project: Option<&PlaceId>, related: &[ItemId]) -> bool {
    let id = |s: &str| {
        (1..=128).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    project.is_none_or(|place| id(&place.0))
        && related.len() <= 8
        && related.iter().all(|item| id(item.as_str()))
}

pub(super) fn validate_fact(fact: &Remember) -> Result<()> {
    if fact.sentence.len() > 4 * 280 {
        return Err(Error::Invalid);
    }
    if secret(&fact.sentence) {
        return Err(Error::Secret);
    }
    if !akash_cards::typed_text(&fact.sentence, 280)
        || !valid_context(fact.scope.project(), &fact.related)
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

fn secret(sentence: &str) -> bool {
    let text = sentence.nfkc().collect::<String>().to_lowercase();
    let compact: String = text.chars().filter(|c| c.is_alphanumeric()).collect();
    [
        "password",
        "passphrase",
        "passwd",
        "privatekey",
        "apikey",
        "accesskey",
        "secretkey",
        "apitoken",
        "accesstoken",
        "clientsecret",
        "recoverycode",
        "sshkey",
    ]
    .iter()
    .any(|label| compact.contains(label))
        || text
            .match_indices(|c: char| c.is_ascii_alphanumeric())
            .any(|(at, _)| {
                if text[..at].ends_with(char::is_alphanumeric) {
                    return false;
                }
                let rest = &text[at..];
                [
                    "sk-",
                    "ghp_",
                    "gho_",
                    "ghs_",
                    "ghu_",
                    "ghr_",
                    "github_pat_",
                    "xoxb-",
                    "bearer ",
                ]
                .iter()
                .any(|prefix| rest.starts_with(prefix))
                    || ["pwd", "key", "token", "secret"].iter().any(|label| {
                        rest.strip_prefix(label).is_some_and(|s| {
                            s.starts_with(" is ") || s.trim_start().starts_with([':', '='])
                        })
                    })
            })
        || text
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| word.len() >= 24 && word.contains(|c: char| c.is_ascii_digit()))
}
