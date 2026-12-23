//! Answers a request with the items it most likely means, best first.

use std::collections::HashMap;

use akash_proto::{Hit, ItemId, Relation};

use super::{Entry, Index, USUAL, why};
use crate::{
    Query,
    describe::{Field, MOST_READ, start},
    meaning::{Direction, NOWHERE, toward},
    vocabulary::{Asked, MOST_TERMS, Reading},
    words::{Age, is_filler, is_particle, is_time, repeats_period, words},
};

/// A request word counts as answered from here. Below, its meaning may still help.
const ANSWERED: f32 = 0.4;
/// Whatever scores less is no hit.
const LEAST: f32 = 0.3;
/// When nothing in the store scores this much, all hits are guesses, and a few will do.
const LIKELY: f32 = 0.5;
const GUESSES: usize = 3;

/// How well an item's own words cover a request.
struct Coverage {
    /// For each word of the request, how surely this item says it.
    sure: [f32; MOST_TERMS],
    /// Which words of the request stand side by side here too.
    pairs: u16,
    /// The share of the title that the request names.
    title: f32,
}

struct Ranked<'a> {
    entry: &'a Entry,
    passes: bool,
    score: f32,
    linked_to: Option<&'a Entry>,
}

impl Index {
    pub fn find(&self, query: &Query, now_ms: i64) -> Vec<Hit> {
        let limit = if query.limit == 0 { USUAL } else { query.limit };
        let said = words(start(&query.text, MOST_READ));
        if said.is_empty() && !query.text.trim().is_empty() {
            return Vec::new();
        }
        let age = said.iter().find_map(|word| Age::asked_by(&word.plain));
        let mut asked: Vec<Asked> = Vec::new();
        for (i, word) in said.iter().enumerate() {
            // Far more than are compared, so that a pasted book takes no longer.
            if asked.len() == 4 * MOST_TERMS {
                break;
            }
            let plain = &word.plain;
            if is_filler(plain) || asked.iter().any(|known| known.plain == *plain) {
                continue;
            }
            let next = said.get(i + 1).map(|next| &next.plain);
            let next = next.filter(|next| !is_filler(next) || is_particle(next));
            asked.push(Asked {
                plain: plain.clone(),
                joined: next.map(|next| format!("{plain}{next}")),
            });
        }
        if query.since_ms.is_some() || query.until_ms.is_some() {
            asked.retain(|word| !repeats_period(&word.plain));
        } else if asked.iter().any(|word| !is_time(&word.plain)) {
            asked.retain(|word| !is_time(&word.plain));
        }
        if asked.is_empty() {
            return self.around_now(query, limit, now_ms);
        }
        let reading = self.vocabulary.read(asked, &self.meaning);
        let (ranked, weights) = self.rank(query, &reading, age, now_ms);
        ranked
            .into_iter()
            .take(limit)
            .map(|hit| {
                let because = why::because(
                    &hit.entry.item,
                    &reading,
                    &weights,
                    &self.vocabulary,
                    hit.linked_to.map(|entry| entry.item.title.as_str()),
                );
                hit.entry.hit(hit.score, Some(because))
            })
            .collect()
    }

    /// Everything that passes the filters, what is closest to now first.
    fn around_now(&self, query: &Query, limit: usize, now_ms: i64) -> Vec<Hit> {
        let mut near: Vec<(f32, &Entry)> = self
            .entries
            .values()
            .filter(|entry| entry.passes(query))
            .map(|entry| (entry.freshness(now_ms, 14.0), entry))
            .collect();
        near.sort_by(best_first);
        let near = near.into_iter().take(limit);
        near.map(|(score, entry)| entry.hit(score, None)).collect()
    }

    fn rank(
        &self,
        query: &Query,
        reading: &Reading,
        age: Option<Age>,
        now_ms: i64,
    ) -> (Vec<Ranked<'_>>, Vec<f32>) {
        // What the filters leave out still counts for its links: the photos linked to
        // a person's letter are found by that person's name.
        let entries: Vec<(&Entry, bool, Coverage)> = self
            .entries
            .values()
            .map(|entry| (entry, entry.passes(query), entry.cover(reading)))
            .collect();
        let passing = || entries.iter().filter(|(_, passes, _)| *passes);
        let among = passing().count();
        let weights: Vec<f32> = (0..reading.terms.len())
            .map(|term| rarity(among, passing().map(|(.., said)| said.sure[term]).sum()))
            .collect();
        let total: f32 = weights.iter().sum();

        let mut open_directions: HashMap<u16, Option<Direction>> = HashMap::new();
        let mut ranked: Vec<Ranked> = Vec::with_capacity(entries.len());
        for (entry, passes, said) in &entries {
            let covered: f32 = said
                .sure
                .iter()
                .zip(&weights)
                .map(|(s, w)| s * w)
                .sum::<f32>()
                / total;
            let side_by_side = said.pairs.count_ones() as f32 / (weights.len() - 1).max(1) as f32;
            let words = covered + (1.0 - covered) * 0.25 * side_by_side;

            // Meaning is only asked about the words the item leaves open, so that a
            // word they share does not count twice.
            let open = (0..weights.len())
                .filter(|term| said.sure[*term] < ANSWERED)
                .fold(0u16, |open, term| open | 1 << term);
            let direction = open_directions
                .entry(open)
                .or_insert_with(|| direction_of(open, reading, &weights));
            let meaning = direction
                .as_ref()
                .map_or(0.0, |direction| implied(entry.nearest(direction)));
            let mut score = words + (1.0 - words) * meaning;

            let misses_kind =
                (0..weights.len()).any(|term| reading.terms[term].is_kind && open & 1 << term != 0);
            if misses_kind {
                score *= 0.8;
            }
            score *= 0.95 + 0.05 * said.title;
            score *= match age {
                Some(Age::Latest) => 0.5 + 0.5 * entry.freshness(now_ms, 5.0),
                Some(Age::Older) => 1.0 - 0.5 * entry.freshness(now_ms, 14.0),
                None => 0.9 + 0.1 * entry.freshness(now_ms, 14.0),
            };
            ranked.push(Ranked {
                entry,
                passes: *passes,
                score,
                linked_to: None,
            });
        }
        self.follow_links(&mut ranked);
        let is_guess = ranked.iter().all(|hit| hit.score < LIKELY);
        ranked.retain(|hit| hit.passes);
        let best = ranked.iter().map(|hit| hit.score).fold(0.0, f32::max);
        ranked.retain(|hit| hit.score >= f32::max(LEAST, 0.4 * best));
        ranked.sort_by(|a, b| best_first(&(a.score, a.entry), &(b.score, b.entry)));
        if is_guess {
            ranked.truncate(GUESSES);
        }
        (ranked, weights)
    }

    /// Lifts what is linked to the best hits, though never above them.
    fn follow_links<'a>(&'a self, ranked: &mut [Ranked<'a>]) {
        let mut best: Vec<&Ranked> = ranked.iter().filter(|hit| hit.score >= LIKELY).collect();
        best.sort_by(|a, b| best_first(&(a.score, a.entry), &(b.score, b.entry)));
        best.truncate(8);
        let Some(top) = best.first().map(|hit| hit.score) else {
            return;
        };
        best.retain(|hit| hit.score >= 0.6 * top);
        let mut lifts: HashMap<&ItemId, (f32, f32, &Entry)> = HashMap::new();
        for hit in best {
            // Asked for a person's photos, the filters leave out the letter they are
            // linked to. The link is then all that tells they are meant.
            let trust = if hit.passes { 1.0 } else { 1.5 };
            for (other, relation, _) in self.links(&hit.entry.item) {
                let share = match relation {
                    Relation::Mentions => 0.3,
                    _ => 0.4,
                };
                let lift = trust * share * hit.score;
                let id = &other.item.id;
                let most = lifts.entry(id).or_insert((0.0, 0.0, hit.entry));
                if lift > most.0 {
                    *most = (lift, hit.score, hit.entry);
                }
            }
        }
        for hit in ranked {
            if let Some((lift, above, from)) = lifts.get(&hit.entry.item.id) {
                let lifted = (hit.score + (1.0 - hit.score) * lift).min(0.98 * above);
                if lifted > hit.score {
                    hit.score = lifted;
                    hit.linked_to = Some(from);
                }
            }
        }
    }
}

impl Entry {
    fn passes(&self, query: &Query) -> bool {
        let (from, until) = self.moment;
        (query.kinds.is_empty() || query.kinds.contains(&self.item.kind()))
            // What ends at midnight is not on the new day.
            && query.since_ms.is_none_or(|since| from >= since || until > since)
            && query.until_ms.is_none_or(|end| from < end)
    }

    fn cover(&self, reading: &Reading) -> Coverage {
        let mut sure = [0.0f32; MOST_TERMS];
        let mut pairs = 0u16;
        let mut named = 0;
        // Where the last word was that the request could mean, and which it could be.
        let mut before = (0, Field::Title, 0u16);
        for (at, said) in self.said.iter().enumerate() {
            let alike = reading.of(said.word());
            if alike.is_empty() {
                continue;
            }
            let field = said.field();
            let mut here = 0u16;
            for (term, likely) in alike {
                let weight = field.weight(reading.terms[*term].is_name);
                sure[*term] = sure[*term].max(likely * weight);
                here |= 1 << term;
            }
            named += i32::from(field == Field::Title);
            if (before.0 + 1, before.1) == (at, field) {
                pairs |= here & (before.2 << 1) | before.2 & (here << 1);
            }
            before = (at, field, here);
        }
        let title = self
            .said
            .iter()
            .take_while(|said| said.field() == Field::Title);
        Coverage {
            sure,
            pairs,
            title: named as f32 / title.count().max(1) as f32,
        }
    }
}

/// What some words of a request mean together, the telling ones most.
fn direction_of(terms: u16, reading: &Reading, weights: &[f32]) -> Option<Direction> {
    let mut sum = NOWHERE.map(f32::from);
    for (t, term) in reading.terms.iter().enumerate() {
        if let Some(direction) = &term.direction
            && terms & 1 << t != 0
        {
            for (sum, part) in sum.iter_mut().zip(direction) {
                *sum += f32::from(*part) * weights[t];
            }
        }
    }
    Some(toward(&sum)).filter(|direction| *direction != NOWHERE)
}

/// How far a passage answers words it does not say, given how close they are in meaning.
/// Most unrelated texts are a little close, and that says nothing.
fn implied(near: f32) -> f32 {
    0.5 * ((near - 0.1) / 0.6).clamp(0.0, 1.0)
}

/// How much a word tells when it is said about `with` times in `all` items.
fn rarity(all: usize, with: f32) -> f32 {
    let (all, with) = (all as f32, with.max(0.5));
    (1.0 + (all - with).max(0.0) / (with + 0.5)).ln().max(0.05)
}

fn best_first(a: &(f32, &Entry), b: &(f32, &Entry)) -> std::cmp::Ordering {
    b.0.total_cmp(&a.0)
        .then_with(|| a.1.item.id.cmp(&b.1.item.id))
}
