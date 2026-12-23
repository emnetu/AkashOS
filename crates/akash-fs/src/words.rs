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
                    // "Kenji's" is about Kenji, "she'll" about her. "Don't" is one word.
                    let ending = rest.split(|c: char| !c.is_alphanumeric()).next();
                    let ending = ending.unwrap_or_default().to_lowercase();
                    if ["s", "d", "m", "ll", "re", "ve"].contains(&ending.as_str()) {
                        chars.nth(ending.len() - 1);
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

/// Words that shape a request without saying what it is about. "Nothing" is not here,
/// because a photo of an empty room may say it.
pub(crate) fn is_filler(plain: &str) -> bool {
    static FILLER: LazyLock<HashSet<&str>> = LazyLock::new(|| {
        "a about after again against all along already also although always am among an and
        another any anybody anyone anything anyway anywhere are arent around as ask asked asking
        at back be because been before behind being beside besides between beyond both bring but
        by came can cant come could couldnt create created current currently did didnt display do
        does doesnt doing dont down during each either else enough etc even ever every everybody
        everyone everything except fetch few find finding for from further gave get gets getting
        give given go goes going gone gonna got had hadnt happen happened happening happens has
        hasnt have havent having he hello help her here hers herself hey hi him himself his how i
        id if ill im in instead into is isnt it itll its itself ive just kind know let lets list
        look looking looks lot lots made make makes making many may maybe me might mine more most
        much must my myself need needed needs neither never no nor not of oh ok okay on once one
        ones only onto open or other our ours ourselves out over own per perhaps please pull put
        quite rather really remember right said same saw say saying says search see seen send
        sending sends sent shall she should shouldnt show showing since so some somebody someone
        something sometimes somewhere still stuff such sure take tell than thank thanks that thats
        the their theirs them themselves then there these they theyd theyll theyre theyve thing
        things think this those though thought through till to told too toward towards trying
        unless until up upon us use used very view wanna want wanted wants was wasnt way we well
        went were werent weve what whatever whats when whenever where whereas whether which while
        who whom whos whose why will with within without wont would wouldnt write writes writing
        written wrote yes yet you youd youll your youre yours yourself yourselves youve"
            .split_ascii_whitespace()
            .collect()
    });
    FILLER.contains(plain) || Age::asked_by(plain).is_some()
}

/// Times are for [`crate::Query::since_ms`] and `until_ms`. As words they only count
/// when a request has neither those nor other words.
pub(crate) fn is_time(plain: &str) -> bool {
    const TIME: &str =
        "ago date dates day days last month months next now quarter quarters soon time times today
        tomorrow tonight upcoming week weeks year years yesterday";
    TIME.split_ascii_whitespace().any(|word| word == plain)
}

/// Once a period is given, these only repeat it. Without one they say something: "Sunday
/// lunch", "who is coming".
pub(crate) fn repeats_period(plain: &str) -> bool {
    const WHEN: &str = "monday tuesday wednesday thursday friday saturday sunday weekend january
        february march april june july august september october november december morning noon
        afternoon evening night coming";
    is_time(plain) || WHEN.split_ascii_whitespace().any(|word| word == plain)
}

/// Small words that make a new word when attached to one: "set up", "setup".
pub(crate) fn is_particle(plain: &str) -> bool {
    matches!(plain, "up" | "in" | "out" | "on" | "down" | "over" | "back")
}

/// Which of several alike a request is after.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Age {
    Latest,
    Older,
}

impl Age {
    pub fn asked_by(plain: &str) -> Option<Self> {
        match plain {
            "latest" | "new" | "newest" | "recent" | "recently" | "lately" => Some(Self::Latest),
            "older" | "oldest" | "previous" => Some(Self::Older),
            _ => None,
        }
    }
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
        assert_eq!(plain("She’ll say I'd"), ["she", "say", "i"]);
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
