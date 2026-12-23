//! Which questions AkashOS answers from its own records. It knows them by their words, and
//! only when no word is left that would make it another question.

use crate::Day;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    /// "Where did I stop yesterday?"
    Stopped(Day),
}

pub fn read(request: &str) -> Option<Question> {
    stopped(Said::new(request))
}

fn stopped(mut said: Said) -> Option<Question> {
    let asked = said.take(&["where"])
        && said.take(&[
            "did i stop",
            "have i stopped",
            "i stopped",
            "did i leave off",
            "i left off",
            "was i",
        ]);
    let day = if said.take(&["yesterday", "last night"]) {
        Day::Yesterday
    } else if said.take(&["today", "this morning"]) {
        Day::Today
    } else {
        said.take(&["last time", "last"]);
        Day::Last
    };
    (asked && said.is_done()).then_some(Question::Stopped(day))
}

/// Words that a question can have or not and still be the same.
const FILLERS: [&str; 17] = [
    "again", "at", "code", "evening", "exactly", "in", "it", "my", "on", "please", "s", "so",
    "the", "then", "work", "working", "with",
];

/// The words of a question without anything around them, and whatever was understood so far
/// taken out.
#[derive(Clone)]
struct Said(String);

impl Said {
    fn new(request: &str) -> Self {
        let request = request.to_lowercase();
        let words = request.split(|c: char| !c.is_alphanumeric());
        let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
        Self(format!(" {} ", words.join(" ")))
    }

    /// Takes the first of these out that is in there.
    fn take(&mut self, phrases: &[&str]) -> bool {
        phrases.iter().any(|phrase| {
            let phrase = format!(" {phrase} ");
            let Some(at) = self.0.find(&phrase) else {
                return false;
            };
            self.0.replace_range(at..at + phrase.len(), " ");
            true
        })
    }

    fn is_done(&self) -> bool {
        self.0
            .split_whitespace()
            .all(|word| FILLERS.contains(&word))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_known_by_its_words_whatever_is_around_them() {
        for (asked, day) in [
            ("Where did I stop yesterday?", Day::Yesterday),
            ("where did i stop working last night", Day::Yesterday),
            ("So, where was I yesterday evening?", Day::Yesterday),
            ("Where did I stop?", Day::Last),
            ("where did I leave off last time", Day::Last),
            ("Where was I this morning?", Day::Today),
        ] {
            assert_eq!(read(asked), Some(Question::Stopped(day)), "{asked}");
        }
    }

    #[test]
    fn a_question_that_says_more_is_another_one() {
        for asked in [
            "Where did I stop the ferry simulation yesterday?",
            "Where was I on holiday last year?",
            "Where did Mira stop yesterday?",
            "Why did I stop yesterday?",
            "Remind me where I stopped",
            "stop",
            "",
        ] {
            assert_eq!(read(asked), None, "{asked}");
        }
    }
}
