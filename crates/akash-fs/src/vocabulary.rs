//! Every word the store uses, and which of them a request could mean.

use std::collections::HashMap;

use crate::{
    describe::Field,
    meaning::{Direction, Meaning, NOWHERE, closeness},
    words::stem,
};

/// Longer requests are cut to this many distinct words.
pub(crate) const MOST_TERMS: usize = 16;
/// What is longer is a key or a number that was pasted. Only the very same one will do,
/// and looking for slips in it would take seconds.
const LONGEST_WORD: usize = 40;

#[derive(Default)]
pub(crate) struct Vocabulary {
    ids: HashMap<String, u32>,
    known: Vec<Known>,
    /// What each known word means.
    directions: Vec<Direction>,
    /// Places in `known` whose word is gone from the store.
    free: Vec<u32>,
}

struct Known {
    plain: String,
    stem: String,
    letters: u32,
    stem_letters: u32,
    /// How often it is used. Nothing matches a word that is gone from the store.
    uses: u32,
    /// How often it is somebody's name.
    as_name: u32,
    /// How often it says what kind of thing an item is.
    as_kind: u32,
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
}

impl Reading {
    /// Which terms a known word could stand for, and how surely.
    pub fn of(&self, word: u32) -> &[(usize, f32)] {
        match self.lookup[word as usize] {
            0 => &[],
            group => &self.groups[usize::from(group) - 1],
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
    pub fn learn(&mut self, plain: &str, field: Field, meaning: &Meaning) -> u32 {
        let id = match self.ids.get(plain) {
            Some(id) => *id,
            None => {
                let stem = stem(plain);
                let known = Known {
                    plain: plain.into(),
                    letters: letters(plain),
                    stem_letters: letters(&stem),
                    stem,
                    uses: 0,
                    as_name: 0,
                    as_kind: 0,
                };
                let direction = meaning.of_word(plain).unwrap_or(NOWHERE);
                let id = match self.free.pop() {
                    Some(id) => {
                        self.known[id as usize] = known;
                        self.directions[id as usize] = direction;
                        id
                    }
                    None => {
                        self.known.push(known);
                        self.directions.push(direction);
                        self.known.len() as u32 - 1
                    }
                };
                self.ids.insert(plain.into(), id);
                id
            }
        };
        let known = &mut self.known[id as usize];
        known.uses += 1;
        known.as_name += u32::from(field.is_person());
        known.as_kind += u32::from(field == Field::Kind);
        id
    }

    /// Undoes one [`Self::learn`].
    pub fn forget(&mut self, word: u32, field: Field) {
        let known = &mut self.known[word as usize];
        known.uses -= 1;
        known.as_name -= u32::from(field.is_person());
        known.as_kind -= u32::from(field == Field::Kind);
        if known.uses == 0 {
            self.ids.remove(&known.plain);
            self.free.push(word);
        }
    }

    pub fn id(&self, plain: &str) -> Option<u32> {
        self.ids.get(plain).copied()
    }

    /// Compares a request with the store. The last word may still be half typed.
    pub fn read(&self, asked: Vec<Asked>, meaning: &Meaning) -> Reading {
        let mut asked = self.split(asked, meaning);
        asked.truncate(MOST_TERMS);
        let mut reading = Reading {
            terms: Vec::with_capacity(asked.len()),
            lookup: vec![0; self.known.len()],
            groups: Vec::new(),
        };
        let mut real_words = Vec::new();
        for (t, Asked { plain, joined }) in asked.iter().enumerate() {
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

    fn in_use(&self) -> impl Iterator<Item = (usize, &Known)> {
        self.known.iter().enumerate().filter(|(_, k)| k.uses > 0)
    }

    /// The same word, perhaps with another ending. Some endings make another word:
    /// "present" is no "presentation". What they mean tells.
    fn same(&self, plain: &str, direction: Option<&Direction>) -> Vec<(usize, f32)> {
        let stem = stem(plain);
        let wanted = letters(&stem);
        self.in_use()
            .filter(|(_, known)| known.stem_letters == wanted && known.stem == stem)
            .map(|(word, known)| {
                let near = direction.map_or(1.0, |own| closeness(own, &self.directions[word]));
                match known.plain == plain {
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
        self.in_use()
            .filter(|(_, known)| wanted & !known.letters == 0 && known.plain.starts_with(plain))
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
            if (known.letters ^ wanted).count_ones() > 2 * slips + 3 {
                return None;
            }
            // Short roots are too alike: "lodging" is not a slip for "long".
            let root = (asked_stem.len() > 4).then(|| edits(&asked_stem, &known.stem, slips));
            let whole = edits(plain, &known.plain, slips);
            let edits = whole.into_iter().chain(root.flatten()).min()?;
            // In short words a wrong first letter usually means another word.
            let starts_alike = plain.as_bytes()[..1] == known.plain.as_bytes()[..1]
                || plain.bytes().take(2).eq(known.plain.bytes().take(2).rev());
            (starts_alike || !short).then_some(edits)
        };
        self.in_use()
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
        for (word, known) in self.in_use() {
            for (term, plain, direction) in &wanted {
                let near = closeness(direction, &self.directions[word]);
                // "Head" is close to "headcount" only because it is a part of it.
                let is_part = || known.plain.contains(*plain) || plain.contains(&known.plain);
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
        let knows = |plain: &str| self.ids.contains_key(plain);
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
