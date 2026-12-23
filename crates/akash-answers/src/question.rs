//! Which questions AkashOS answers from its own records. It knows them by their words, and
//! only when no word is left that would make it another question.

use crate::Day;

/// What a question is about, when it isn't about mail, notes, tasks and the like.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    /// "Where did I stop yesterday?"
    Stopped(Day),
    /// "What did the agents do last night?" Without a day: "What are the agents doing?"
    Agents(Option<Day>),
    /// "Why is my computer slow?"
    Computer,
    /// "Where is this name used?" Without a name it's the one at the caret.
    Uses(Option<String>),
    /// "Which test failed?" It is surely about this, and nothing AkashOS keeps answers it.
    Unseen(Subject),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    /// This computer and what runs on it.
    Computer,
    /// What the person did, and what builds and tests said.
    Work,
    Agents,
    /// A project as it is: its files, its history.
    Project,
}

pub fn read(request: &str) -> Option<Question> {
    let said = Said::new(request);
    let known = [stopped, agents, computer, tests];
    known.into_iter().find_map(|read| read(said.clone()))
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
    let day = said.day();
    (asked && said.is_done()).then_some(Question::Stopped(day))
}

fn agents(mut said: Said) -> Option<Question> {
    let asked = said.take(&["what"]) && said.take(&["agents", "agent"]);
    let now = said.take(&["are", "is"]) && said.take(&["doing"]);
    let did = said.take(&["did", "have", "has"]) && said.take(&["do", "done"]);
    let day = said.day();
    let day = (!now).then_some(day);
    (asked && (now || did) && said.is_done()).then_some(Question::Agents(day))
}

fn computer(mut said: Said) -> Option<Question> {
    let asked = said.take(&[
        "why is",
        "why s",
        "what makes",
        "what is making",
        "what slows",
    ]);
    let it = said.take(&["computer", "machine", "laptop", "pc"]);
    said.take(&["slow", "sluggish", "down"]);
    (asked && it && said.is_done()).then_some(Question::Computer)
}

/// Builds and tests run in a terminal, and nothing records how they ended.
fn tests(mut said: Said) -> Option<Question> {
    let asked = said.take(&["which", "why did", "did", "do"]);
    let it = said.take(&["test", "tests", "build"]);
    let ended = said.take(&["failed", "fail", "pass", "succeed", "break"]);
    (asked && it && ended && said.is_done()).then_some(Question::Unseen(Subject::Work))
}

/// Words that a question can have or not and still be the same.
const FILLERS: [&str; 20] = [
    "again", "all", "at", "code", "exactly", "in", "it", "my", "now", "on", "please", "right", "s",
    "so", "the", "then", "this", "work", "working", "with",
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

    fn day(&mut self) -> Day {
        if self.take(&["yesterday evening", "yesterday"]) {
            Day::Yesterday
        } else if self.take(&["last night", "overnight", "during the night", "tonight"]) {
            Day::LastNight
        } else if self.take(&["today", "this morning"]) {
            Day::Today
        } else {
            self.take(&["last time", "last"]);
            Day::Last
        }
    }

    fn is_done(&self) -> bool {
        let mut left = self.0.split_whitespace();
        left.all(|word| FILLERS.contains(&word))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_known_by_its_words_whatever_is_around_them() {
        use Question::{Agents, Computer, Stopped, Unseen};
        for (asked, meant) in [
            ("Where did I stop yesterday?", Stopped(Day::Yesterday)),
            (
                "where did i stop working last night",
                Stopped(Day::LastNight),
            ),
            (
                "So, where was I yesterday evening?",
                Stopped(Day::Yesterday),
            ),
            ("Where did I stop?", Stopped(Day::Last)),
            ("where did I leave off last time", Stopped(Day::Last)),
            ("Where was I this morning?", Stopped(Day::Today)),
            (
                "What did the agents do last night?",
                Agents(Some(Day::LastNight)),
            ),
            ("what have my agents done today", Agents(Some(Day::Today))),
            ("What did the agents do?", Agents(Some(Day::Last))),
            ("What are the agents doing right now?", Agents(None)),
            ("Why is my computer slow?", Computer),
            ("Why's this computer so slow", Computer),
            ("What slows my laptop down?", Computer),
            ("Which test failed?", Unseen(Subject::Work)),
            ("Did the build pass?", Unseen(Subject::Work)),
        ] {
            assert_eq!(read(asked), Some(meant), "{asked}");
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
            "What did the travel agents do about Lisbon?",
            "Why is my computer slow, asks Kenji",
            "Why is the shop slow?",
            "What did Mira do last night?",
            "Which mail failed?",
            "stop",
            "",
        ] {
            assert_eq!(read(asked), None, "{asked}");
        }
    }
}
