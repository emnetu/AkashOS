//! Every word the store uses, and which of them a request could mean.

use std::hash::{BuildHasher, RandomState};

use hashbrown::HashTable;

use crate::{
    describe::Field,
    meaning::{Direction, Meaning, closeness},
    words::stem,
};

/// Longer requests are cut to this many distinct words.
pub(crate) const MOST_TERMS: usize = 16;
/// What is longer is a key or a number that was pasted. Only the very same one will do,
/// and looking for slips in it would take seconds.
const LONGEST_WORD: usize = 40;
/// More different words than the mail of many years has. Every search looks at each of
/// them, and mail can bring any number of made-up ones.
const MOST_WORDS: usize = 2_000_000;
/// How many of them have a direction, which takes far more room than the word.
const MOST_MEANINGS: usize = 100_000;
/// Words beyond the first [`MOST_WORDS`] get a number from here on, worked out from the
/// word itself. They are found when a request says the very same word.
const UNLISTED: u32 = 1 << 27;

pub(crate) struct Vocabulary {
    /// The place of each word in `known`.
    places: HashTable<u32>,
    hasher: RandomState,
    known: Vec<Known>,
    /// Which letters each known word has, and which its stem. Every search goes through
    /// these several times, so they are kept apart from the rest.
    letters: Vec<(u32, u32)>,
    /// Places in `known` whose word is gone from the store.
    free: Vec<u32>,
    /// How many words have a direction.
    meanings: usize,
    most_words: usize,
    most_meanings: usize,
}

#[derive(Default)]
struct Known {
    plain: Box<str>,
    /// Nothing when the word is its own stem.
    stem: Option<Box<str>>,
    /// What it means. Nothing for noise.
    direction: Option<Box<Direction>>,
    /// How often it is used. Nothing matches a word that is gone from the store.
    uses: u32,
    /// How often it is somebody's name.
    as_name: u32,
    /// How often it says what kind of thing an item is.
    as_kind: u32,
}

impl Known {
    fn stem(&self) -> &str {
        self.stem.as_deref().unwrap_or(&self.plain)
    }

    fn closeness(&self, direction: &Direction) -> f32 {
        let own = self.direction.as_deref();
        own.map_or(0.0, |own| closeness(direction, own))
    }
}

/// One word as it was asked.
pub(crate) struct Asked {
    pub plain: String,
    /// With the next one attached: "set up" may mean "setup".
    pub joined: Option<String>,
}

/// One word of a request, understood.
#[derive(Default)]
pub(crate) struct Term {
    /// Nothing when it is no word at all, to the store or to the language.
    pub direction: Option<Direction>,
    pub is_name: bool,
    pub is_kind: bool,
}

/// A request, compared with every word in the store.
pub(crate) struct Reading {
    pub terms: Vec<Term>,
    /// For each known word, 0 or one more than its place in `groups`.
    lookup: Vec<u16>,
    groups: Vec<Vec<(usize, f32)>>,
    /// The number each term has where it is not listed.
    unlisted: Vec<(u32, [(usize, f32); 1])>,
}

impl Reading {
    /// Which terms a known word could stand for, and how surely.
    pub fn of(&self, word: u32) -> &[(usize, f32)] {
        match self.lookup.get(word as usize) {
            Some(0) => &[],
            Some(group) => &self.groups[usize::from(*group) - 1],
            None => {
                let mut terms = self.unlisted.iter();
                let term = terms.find(|(number, _)| *number == word);
                term.map_or(&[], |(_, term)| term)
            }
        }
    }

    fn add(&mut self, word: usize, term: usize, sure: f32) {
        if self.lookup[word] == 0 {
            let Ok(group) = u16::try_from(self.groups.len() + 1) else {
                return;
            };
            self.groups.push(Vec::new());
            self.lookup[word] = group;
        }
        let group = &mut self.groups[usize::from(self.lookup[word]) - 1];
        match group.iter_mut().find(|(t, _)| *t == term) {
            Some((_, known)) => *known = known.max(sure),
            None => group.push((term, sure)),
        }
    }
}

impl Vocabulary {
    pub fn new() -> Self {
        Self::with_room_for(MOST_WORDS, MOST_MEANINGS)
    }

    fn with_room_for(most_words: usize, most_meanings: usize) -> Self {
        Self {
            places: HashTable::new(),
            hasher: RandomState::new(),
            known: Vec::new(),
            letters: Vec::new(),
            free: Vec::new(),
            meanings: 0,
            most_words,
            most_meanings,
        }
    }

    /// Counts one more use of a word and returns its number.
    pub fn learn(&mut self, plain: &str, field: Field, meaning: &Meaning) -> u32 {
        let mut word = self.number(plain);
        if word >= UNLISTED && self.places.len() < self.most_words {
            word = self.list(plain, meaning);
        }
        if let Some(known) = self.known.get_mut(word as usize) {
            known.uses += 1;
            known.as_name += u32::from(field.is_person());
            known.as_kind += u32::from(field == Field::Kind);
        }
        word
    }

    fn list(&mut self, plain: &str, meaning: &Meaning) -> u32 {
        let stem = stem(plain);
        let has_room = self.meanings < self.most_meanings;
        let direction = has_room.then(|| meaning.of_word(plain)).flatten();
        self.meanings += usize::from(direction.is_some());
        let word = self.free.pop().unwrap_or_else(|| {
            self.known.push(Known::default());
            self.letters.push((0, 0));
            self.known.len() as u32 - 1
        });
        self.letters[word as usize] = (letters(plain), letters(&stem));
        self.known[word as usize] = Known {
            plain: plain.into(),
            stem: (stem != plain).then(|| stem.into()),
            direction: direction.map(Box::new),
            ..Known::default()
        };
        let hash = |word: &u32| self.hasher.hash_one(&*self.known[*word as usize].plain);
        self.places.insert_unique(hash(&word), word, hash);
        word
    }

    /// Undoes one [`Self::learn`].
    pub fn forget(&mut self, word: u32, field: Field) {
        let Some(known) = self.known.get_mut(word as usize) else {
            return;
        };
        known.uses -= 1;
        known.as_name -= u32::from(field.is_person());
        known.as_kind -= u32::from(field == Field::Kind);
        if known.uses == 0 {
            let gone = std::mem::take(known);
            let hash = self.hasher.hash_one(&*gone.plain);
            if let Ok(place) = self.places.find_entry(hash, |place| *place == word) {
                place.remove();
            }
            self.letters[word as usize] = (0, 0);
            self.meanings -= usize::from(gone.direction.is_some());
            self.free.push(word);
        }
    }

    /// The number a word goes by, whether the store uses it or not.
    pub fn number(&self, plain: &str) -> u32 {
        let hash = self.hasher.hash_one(plain);
        let is_it = |place: &u32| *self.known[*place as usize].plain == *plain;
        let place = self.places.find(hash, is_it);
        place.copied().unwrap_or_else(|| self.unlisted(plain))
    }

    fn unlisted(&self, plain: &str) -> u32 {
        UNLISTED + self.hasher.hash_one(plain) as u32 % UNLISTED
    }

    /// Compares a request with the store. The last word may still be half typed.
    pub fn read(&self, asked: Vec<Asked>, meaning: &Meaning) -> Reading {
        let mut asked = self.split(asked, meaning);
        asked.truncate(MOST_TERMS);
        let mut reading = Reading {
            terms: Vec::with_capacity(asked.len()),
            lookup: vec![0; self.known.len()],
            groups: Vec::new(),
            unlisted: Vec::with_capacity(asked.len()),
        };
        let mut real_words = Vec::new();
        for (t, Asked { plain, joined }) in asked.iter().enumerate() {
            reading.unlisted.push((self.unlisted(plain), [(t, 1.0)]));
            let is_last = t + 1 == asked.len();
            let is_word = meaning.is_ordinary(plain);
            let own = meaning.of_word(plain);
            let mut alike = self.same(plain, own.as_ref());
            let is_known = !alike.is_empty();
            alike.extend(self.unfinished(plain, is_last, is_word, is_known));
            match (is_known, is_word) {
                (true, _) => {}
                (false, true) => real_words.push(t),
                (false, false) => alike.extend(self.misspelled(plain, 0.85)),
            }
            let best = alike
                .iter()
                .max_by(|a, b| {
                    let (a_known, b_known) = (&self.known[a.0], &self.known[b.0]);
                    a.1.total_cmp(&b.1)
                        .then(a_known.uses.cmp(&b_known.uses))
                        .then_with(|| b_known.plain.cmp(&a_known.plain))
                })
                .map(|(word, sure)| (&self.known[*word], *sure));
            let direction = match best {
                Some((best, _)) if !is_known && !is_word => meaning.of_word(&best.plain),
                _ => own,
            };
            reading.terms.push(Term {
                is_name: best.is_some_and(|(best, sure)| best.as_name > 0 && sure >= 0.7),
                is_kind: best.is_some_and(|(best, sure)| best.as_kind > 0 && sure >= 0.85),
                direction,
            });
            for (word, sure) in alike {
                reading.add(word, t, sure);
            }
            if let Some(joined) = joined {
                let next = asked.get(t + 1);
                let has_next = next.is_some_and(|next| joined.ends_with(&next.plain));
                for (word, sure) in self.same(joined, None) {
                    reading.add(word, t, sure);
                    if has_next {
                        reading.add(word, t + 1, sure);
                    }
                }
            }
        }
        let closest = self.add_alike(&asked, &mut reading);
        // Someone who typed a real word most likely meant it. "Plane" is no slip for
        // "plan" when there are flights.
        for t in real_words {
            if closest[t] < 0.4 {
                for (word, sure) in self.misspelled(&asked[t].plain, 0.5) {
                    reading.add(word, t, sure);
                }
            }
        }
        reading
    }

    /// The words whose letters, or those of their stem, are the right ones.
    fn with(&self, fits: impl Fn(u32, u32) -> bool) -> impl Iterator<Item = (usize, &Known)> {
        let letters = self.letters.iter().enumerate();
        letters
            .filter(move |(_, (whole, stem))| fits(*whole, *stem))
            .map(|(word, _)| (word, &self.known[word]))
    }

    /// The same word, perhaps with another ending. Some endings make another word:
    /// "present" is no "presentation". What they mean tells.
    fn same(&self, plain: &str, direction: Option<&Direction>) -> Vec<(usize, f32)> {
        let stem = stem(plain);
        let wanted = letters(&stem);
        self.with(|_, letters| letters == wanted)
            .filter(|(_, known)| known.stem() == stem)
            .map(|(word, known)| {
                let near = direction.map_or(1.0, |own| known.closeness(own));
                match *known.plain == *plain {
                    true => (word, 1.0),
                    false => (word, ((near - 0.1) / 0.4).clamp(0.3, 1.0) * 0.9),
                }
            })
            .collect()
    }

    fn unfinished(
        &self,
        plain: &str,
        is_last: bool,
        is_word: bool,
        is_known: bool,
    ) -> Vec<(usize, f32)> {
        let least = if is_last { 2 } else { 4 };
        let sure = match (is_last, is_word) {
            (true, false) => 0.9,
            (false, false) => 0.7,
            (true, true) if !is_known => 0.7,
            _ => 0.4,
        };
        if plain.chars().count() < least {
            return Vec::new();
        }
        let wanted = letters(plain);
        self.with(|letters, _| wanted & !letters == 0)
            .filter(|(_, known)| known.plain.starts_with(plain))
            .map(|(word, known)| {
                let typed = plain.len() as f32 / known.plain.len() as f32;
                (word, sure * typed.sqrt())
            })
            .collect()
    }

    fn misspelled(&self, plain: &str, sure: f32) -> Vec<(usize, f32)> {
        let slips = match plain.chars().count() {
            4..=7 => 1,
            8..=LONGEST_WORD => 2,
            _ => return Vec::new(),
        };
        if !plain.chars().all(char::is_alphabetic) {
            return Vec::new();
        }
        let (short, asked_stem, wanted) = (plain.len() < 6, stem(plain), letters(plain));
        let near = |known: &Known| {
            // Short roots are too alike: "lodging" is not a slip for "long".
            let root = (asked_stem.len() > 4).then(|| edits(&asked_stem, known.stem(), slips));
            let whole = edits(plain, &known.plain, slips);
            let edits = whole.into_iter().chain(root.flatten()).min()?;
            // In short words a wrong first letter usually means another word.
            let starts_alike = plain.as_bytes()[..1] == known.plain.as_bytes()[..1]
                || plain.bytes().take(2).eq(known.plain.bytes().take(2).rev());
            (starts_alike || !short).then_some(edits)
        };
        self.with(|letters, _| (letters ^ wanted).count_ones() <= 2 * slips + 3)
            .filter(|(_, known)| known.plain.len() >= 4)
            .filter_map(|(word, known)| Some((word, near(known)?)))
            .map(|(word, edits)| (word, sure - 0.15 * edits.saturating_sub(1) as f32))
            .collect()
    }

    /// Adds other words for the same thing, such as "dad" for "father". For the whole
    /// request at once, because going through the store's words takes the longest.
    /// Tells how close the closest one is to each word of the request.
    fn add_alike(&self, asked: &[Asked], reading: &mut Reading) -> [f32; MOST_TERMS] {
        const LEAST: f32 = 0.27;
        let mut closest = [0.0f32; MOST_TERMS];
        let wanted: Vec<(usize, &String, Direction)> = asked
            .iter()
            .map(|word| &word.plain)
            .enumerate()
            .filter(|(_, plain)| plain.chars().all(char::is_alphabetic))
            .filter_map(|(term, plain)| Some((term, plain, reading.terms[term].direction?)))
            .collect();
        for (word, known) in self.known.iter().enumerate() {
            for (term, plain, direction) in &wanted {
                let near = known.closeness(direction);
                // "Head" is close to "headcount" only because it is a part of it.
                let is_part = || known.plain.contains(*plain) || plain.contains(&*known.plain);
                if near >= LEAST && !is_part() {
                    reading.add(word, *term, (1.3 * (near - 0.1)).min(0.8));
                    closest[*term] = closest[*term].max(near);
                }
            }
        }
        closest
    }

    /// "Floorplan" means "floor plan" when the store only knows it as two words. But
    /// "kitten" is a word of its own, and "hedcount" a slip.
    fn split(&self, asked: Vec<Asked>, meaning: &Meaning) -> Vec<Asked> {
        let knows = |plain: &str| self.number(plain) < UNLISTED;
        let mut parts = Vec::with_capacity(asked.len());
        for word in asked {
            let plain = &word.plain;
            let halves = (3..plain.len().saturating_sub(2))
                .take_while(|_| plain.len() <= LONGEST_WORD)
                .filter(|at| plain.is_char_boundary(*at))
                .map(|at| plain.split_at(at))
                .find(|(a, b)| knows(a) && knows(b))
                .filter(|_| !meaning.is_ordinary(plain))
                .filter(|_| self.same(plain, None).is_empty())
                .filter(|_| self.misspelled(plain, 1.0).is_empty());
            match halves {
                Some((a, b)) => parts.extend([a, b].map(|half| Asked {
                    plain: half.into(),
                    joined: None,
                })),
                None => parts.push(word),
            }
        }
        parts
    }
}

/// How many slips turn one word into another, unless there are more than `most`.
fn edits(a: &str, b: &str, most: u32) -> Option<u32> {
    let longer = a.chars().count().abs_diff(b.chars().count()) as u32;
    let edits = (longer <= most).then(|| strsim::osa_distance(a, b) as u32)?;
    (edits <= most).then_some(edits)
}

/// Which letters a word has. Comparing these first leaves few words to compare fully.
fn letters(plain: &str) -> u32 {
    plain.chars().fold(0, |letters, c| match c {
        'a'..='z' => letters | 1 << (c as u32 - 'a' as u32),
        _ => letters | 1 << (26 + c as u32 % 6),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How surely a request for one word means the word with this number.
    fn sure(vocabulary: &Vocabulary, meaning: &Meaning, plain: &str, word: u32) -> f32 {
        let asked = vec![Asked {
            plain: plain.into(),
            joined: None,
        }];
        let reading = vocabulary.read(asked, meaning);
        reading.of(word).first().map_or(0.0, |(_, sure)| *sure)
    }

    #[test]
    fn words_beyond_the_limit_are_found_as_they_are_written() {
        let meaning = Meaning::load().unwrap();
        let mut vocabulary = Vocabulary::with_room_for(2, 100);
        let mut learn = |plain| vocabulary.learn(plain, Field::Body, &meaning);
        let [harbour, lantern, late] = ["harbour", "lantern", "zyxomatic"].map(&mut learn);
        assert_eq!(learn("zyxomatic"), late);
        assert_eq!(vocabulary.known.len(), 2);

        let sure = |vocabulary: &Vocabulary, plain, word| sure(vocabulary, &meaning, plain, word);
        assert!(sure(&vocabulary, "harb", harbour) > 0.0);
        assert_eq!(sure(&vocabulary, "zyxomatic", late), 1.0);
        assert_eq!(sure(&vocabulary, "zyxom", late), 0.0);
        assert_eq!(sure(&vocabulary, "lantern", late), 0.0);

        // With room again, it is known like any other, and still found where it was
        // written before.
        vocabulary.forget(late, Field::Body);
        vocabulary.forget(lantern, Field::Body);
        let listed = vocabulary.learn("zyxomatic", Field::Body, &meaning);
        assert_eq!((listed, vocabulary.known.len()), (lantern, 2));
        assert!(sure(&vocabulary, "zyxom", listed) > 0.0);
        assert_eq!(sure(&vocabulary, "zyxomatic", listed), 1.0);
        assert_eq!(sure(&vocabulary, "zyxomatic", late), 1.0);
        assert_eq!(sure(&vocabulary, "lantern", listed), 0.0);
    }

    #[test]
    fn only_so_many_words_have_a_direction() {
        let meaning = Meaning::load().unwrap();
        let mut vocabulary = Vocabulary::with_room_for(100, 1);
        let mut learn = |plain| vocabulary.learn(plain, Field::Body, &meaning);
        let [father, ocean] = ["father", "ocean"].map(&mut learn);
        let has = |vocabulary: &Vocabulary, word: u32| {
            let known = &vocabulary.known[word as usize];
            known.direction.is_some()
        };
        assert!(has(&vocabulary, father) && !has(&vocabulary, ocean));
        assert!(sure(&vocabulary, &meaning, "dad", father) > 0.0);
        assert!(sure(&vocabulary, &meaning, "ocaen", ocean) > 0.0);

        vocabulary.forget(father, Field::Body);
        let sea = vocabulary.learn("sea", Field::Body, &meaning);
        assert!(has(&vocabulary, sea));
    }
}
