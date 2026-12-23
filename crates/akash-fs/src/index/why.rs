//! Says why something was found: a few plain words, quoting the item itself.

use std::ops::Range;

use akash_proto::Item;

use crate::{
    describe::{Field, Piece, pieces},
    vocabulary::{Reading, Vocabulary},
    words::{is_filler, words},
};

/// One or two reasons, from the item's own words and what it is linked to.
pub(super) fn because(
    item: &Item,
    reading: &Reading,
    weights: &[f32],
    vocabulary: &Vocabulary,
    linked_to: Option<&str>,
) -> String {
    const MOST: usize = 80;
    let mut found: Vec<Found> = pieces(item)
        .iter()
        .filter_map(|piece| look(piece, reading, weights, vocabulary))
        .collect();
    let mut reasons: Vec<String> = Vec::new();
    while reasons.len() < 2 {
        // The first of equals, because pieces come in the order they matter.
        let Some(best) = found
            .iter()
            .rev()
            .max_by(|a, b| a.worth.total_cmp(&b.worth))
        else {
            break;
        };
        let (told, reason) = (best.terms, best.reason.clone());
        reasons.push(reason);
        found.retain(|other| other.terms & !told != 0);
    }
    if let Some(title) = linked_to.and_then(speakable) {
        reasons.push(format!("linked to {title}"));
    }
    let mut reasons = reasons.into_iter();
    let mut why = reasons
        .next()
        .unwrap_or_else(|| "similar in meaning".into());
    if let Some(more) = reasons.next()
        && why.chars().count() + more.chars().count() + 2 <= MOST
    {
        why = format!("{why}, {more}");
    }
    let mut letters = why.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

struct Found {
    /// Which words of the request this answers.
    terms: u16,
    worth: f32,
    reason: String,
}

fn look(
    piece: &Piece,
    reading: &Reading,
    weights: &[f32],
    vocabulary: &Vocabulary,
) -> Option<Found> {
    let mut runs: Vec<(u16, f32, Range<usize>)> = Vec::new();
    let mut open = false;
    for word in words(&piece.text) {
        let (mut terms, mut worth) = (0u16, 0.0);
        let known = vocabulary.id(&word.plain);
        for (term, likely) in known.map_or(&[][..], |word| reading.of(word)) {
            let weight = piece.field.weight(reading.terms[*term].is_name);
            if likely * weight >= 0.25 {
                terms |= 1 << term;
                worth += likely * weight * weights[*term];
            }
        }
        if terms == 0 {
            open &= is_filler(&word.plain);
            continue;
        }
        let joins = |end: usize| {
            let between = &piece.text[end..word.at.start];
            open && between.len() <= 16
                && between
                    .chars()
                    .all(|c| c.is_alphabetic() || matches!(c, ' ' | '-' | '\'' | '’'))
        };
        match runs.last_mut() {
            Some((all, sum, at)) if joins(at.end) => {
                *sum += if terms & !*all == 0 { 0.0 } else { worth };
                *all |= terms;
                at.end = word.at.end;
            }
            _ => runs.push((terms, worth, word.at)),
        }
        open = true;
    }
    let (terms, worth, at) = runs.into_iter().rev().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let name = || match piece.name {
        "You" => Some("you".into()),
        name => speakable(name),
    };
    let quote = || speakable(&piece.text[at.clone()]);
    let reason = match piece.field {
        Field::From => format!("from {}", name()?),
        Field::With => format!("with {}", name()?),
        Field::By => format!("by {}", name()?),
        Field::To => format!("to {}", name()?),
        Field::Album => format!("in {}", name()?),
        Field::Place => format!("at {}", name()?),
        Field::Project => format!("part of {}", name()?),
        Field::Tag => format!("tagged “{}”", name()?),
        Field::Kind | Field::Role => name()?,
        Field::Title => format!("“{}” in the title", quote()?),
        Field::Gist | Field::Body => format!("mentions “{}”", quote()?),
    };
    Some(Found {
        terms,
        worth,
        reason,
    })
}

/// Part of an item's text as one short plain line, without anything that could be read
/// as markup or an address. A reason has to pass wherever generated text may be shown.
fn speakable(text: &str) -> Option<String> {
    const MOST: usize = 40;
    let mut line = String::new();
    for word in text.split_whitespace() {
        let word: String = word.chars().filter(is_plain).collect();
        if word.is_empty() || is_link(&word) {
            continue;
        }
        let word = without_dots(&word);
        if line.chars().count() + word.chars().count() >= MOST {
            line.push('…');
            break;
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&word);
    }
    (!line.is_empty() && line != "…").then_some(line)
}

/// "lamp.shop" as "lamp shop". A dot inside a word can make an address of it, whatever
/// its ending, except before a single letter or a number: "3 a.m.", "No.5", "2.50".
fn without_dots(word: &str) -> String {
    let may_be_address = |at: usize, dot: char| {
        let (before, after) = (&word[..at], &word[at + dot.len_utf8()..]);
        let ending = after.split(|c: char| !c.is_alphanumeric()).next();
        !before.is_empty()
            && !before.ends_with('.')
            && ending.is_some_and(|it| it.len() > 1 && !it.bytes().all(|b| b.is_ascii_digit()))
    };
    word.char_indices()
        .map(|(at, c)| match c {
            '.' | '。' | '．' | '｡' | '․' | '﹒' if may_be_address(at, c) => ' ',
            _ => c,
        })
        .collect()
}

fn is_plain(c: &char) -> bool {
    // What Unicode calls ignorable, and marks that turn or break a line.
    let is_unseen = matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
        | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}'
        | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}');
    !c.is_control() && !is_unseen && !"<>`*_~[]{}#|\\".contains(*c)
}

fn is_link(word: &str) -> bool {
    const SCHEMES: &str = "http https mailto tel file ftp javascript vbscript data blob";
    const ENDINGS: &str = "com net org io dev co app example test invalid";
    let is_in = |list: &str, part: &str| list.split(' ').any(|known| known == part);
    let word = word.to_lowercase();
    let is_code = word.contains('&') && word.contains(';');
    is_code
        || word.contains("//")
        || word.contains("www.")
        || word.split(['(', '"', '\'']).any(|part| {
            let start = part.split([':', '/', '?']).next().unwrap_or_default();
            let host = start.trim_end_matches(|c: char| !c.is_alphanumeric());
            part.contains(':') && is_in(SCHEMES, start)
                || host
                    .rsplit_once('.')
                    .is_some_and(|(_, ending)| is_in(ENDINGS, ending))
        })
}
