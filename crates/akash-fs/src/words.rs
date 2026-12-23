//! Text as words that can be compared: no case, no accents, no possessives.

use std::{collections::HashSet, ops::Range, sync::LazyLock};

use rust_stemmers::{Algorithm, Stemmer};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// One word and where it stands in its text.
#[derive(Debug, Clone)]
pub(crate) struct Word {
    pub at: Range<usize>,
    pub plain: String,
}

pub(crate) fn words(text: &str) -> Vec<Word> {
    let mut words = Vec::new();
    let mut open: Option<Word> = None;
    let mut chars = text.char_indices();
    while let Some((start, c)) = chars.next() {
        let end = start + c.len_utf8();
        if c.is_alphanumeric() && stands_alone(c) {
            words.extend(open.take());
            let plain = c.into();
            words.push(Word {
                at: start..end,
                plain,
            });
        } else if c.is_alphanumeric() || (open.is_some() && is_combining_mark(c)) {
            let word = open.get_or_insert_with(|| Word {
                at: start..end,
                plain: String::new(),
            });
            word.at.end = end;
            fold(c, &mut word.plain);
        } else if let Some(word) = &mut open {
            let rest = &text[end..];
            let in_number = word.plain.ends_with(|c: char| c.is_ascii_digit())
                && rest.starts_with(|c: char| c.is_ascii_digit());
            match c {
                '\'' | '’' if rest.starts_with(char::is_alphabetic) => {
                    // "Kenji's" is about Kenji. "Don't" is one word.
                    let ending = rest.split(|c: char| !c.is_alphanumeric()).next();
                    if matches!(ending, Some("s" | "S")) {
                        chars.next();
                        words.extend(open.take());
                    }
                }
                ',' if in_number => {}
                '.' if in_number => word.plain.push('.'),
                _ => words.extend(open.take()),
            }
        }
    }
    words.extend(open);
    words
}

/// Chinese and Japanese do not put spaces between words, so each character counts.
fn stands_alone(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}')
}

fn fold(c: char, plain: &mut String) {
    if c.is_ascii() {
        return plain.push(c.to_ascii_lowercase());
    }
    for c in c.to_lowercase().nfkd().filter(|c| !is_combining_mark(*c)) {
        match c {
            'ß' => plain.push_str("ss"),
            'æ' => plain.push_str("ae"),
            'œ' => plain.push_str("oe"),
            'þ' => plain.push_str("th"),
            'ø' => plain.push('o'),
            'đ' | 'ð' => plain.push('d'),
            'ł' => plain.push('l'),
            'ı' => plain.push('i'),
            _ => plain.push(c),
        }
    }
}

/// What "launch", "launches" and "launched" have in common.
pub(crate) fn stem(plain: &str) -> String {
    Stemmer::create(Algorithm::English).stem(plain).into_owned()
}

/// Words that shape a request without saying what it is about.
pub(crate) fn is_filler(plain: &str) -> bool {
    static FILLER: LazyLock<HashSet<&str>> = LazyLock::new(|| {
        "a about again all already also always am an and another any anybody anyone anything
        are arent around as ask asked asking at back be because been being between both bring but
        by came can cant come could couldnt create created current currently did didnt display do
        does doesnt doing dont each either else enough even ever every everybody everyone everything
        fetch find finding for from gave get gets getting give given go goes going gone gonna got
        had has hasnt have havent having he hello help her here hers hey hi him his how i id if ill
        im in instead into is isnt it its ive just kind know let lets list look lot lots looking looks made make
        makes making many may maybe me might mine more most much must my myself need needed needs
        neither never nor not of oh ok okay on one ones only onto open or other our ours out over
        please pull put quite rather really remember right said same saw say saying says search
        see seen send sending sends sent shall she should show showing since so some somebody
        someone something somewhere still stuff such sure take tell than thank thanks that thats
        the their theirs them then there these they theyre thing things think this those though
        thought through to told too trying up upon us use used very view wanna want wanted wants
        was wasnt way we well went were werent weve what whats whatever when whenever where whereas
        whether which while who whom whose why will with within without wont would wouldnt write
        writes writing written wrote yes yet you youre your yours youve"
            .split_ascii_whitespace()
            .collect()
    });
    FILLER.contains(plain) || asks_for_latest(plain)
}

/// Times are for [`crate::Query::since_ms`] and `until_ms`. As words they only count
/// when a request has no others.
pub(crate) fn is_time(plain: &str) -> bool {
    const TIME: &str =
        "ago date dates day days last month months next now quarter quarters soon time times today
        tomorrow tonight week weeks year years yesterday";
    TIME.split_ascii_whitespace().any(|word| word == plain)
}

pub(crate) fn asks_for_latest(plain: &str) -> bool {
    matches!(
        plain,
        "latest" | "new" | "newest" | "recent" | "recently" | "lately"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Vec<String> {
        words(text).into_iter().map(|word| word.plain).collect()
    }

    #[test]
    fn words_compare_across_spellings() {
        assert_eq!(plain("Kenji’s café, RÉSUMÉ"), ["kenji", "cafe", "resume"]);
        assert_eq!(
            plain("Don't pay $2,960.50 — Ærø’s"),
            ["dont", "pay", "2960.50", "aero"]
        );
        assert_eq!(
            plain("蔵ホール at 18:00"),
            ["蔵", "ホ", "ー", "ル", "at", "18", "00"]
        );
        assert_eq!(plain("Cafe\u{301} ﬁle  "), ["cafe", "file"]);
        assert_eq!(plain("🦋 …!"), [""; 0]);
    }

    #[test]
    fn words_know_where_they_stand() {
        let text = "The “Größe” of Ines's lamp";
        let read: Vec<&str> = words(text).iter().map(|w| &text[w.at.clone()]).collect();
        assert_eq!(read, ["The", "Größe", "of", "Ines", "lamp"]);
    }
}
