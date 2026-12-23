//! What the words in the asking field mean, when they mean something to do.
//!
//! The service understands sentences and answers with an [`Offer`], the same kind of thing
//! a button carries. What stands here only finds the names of things that can be done, the
//! way one finds a file by its first letters. It never guesses: words that fit nothing are
//! a question.

use akash_proto::{Glance, Offer};

/// What stands in the field.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Words {
    pub text: String,
    parts: Vec<String>,
}

impl Words {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.trim().to_owned(),
            parts: parts(text),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// Whether each of them begins a word of this name, so "op te" finds "Open a terminal".
    /// Nothing typed fits everything.
    pub fn fit(&self, name: &str) -> bool {
        let name = parts(name);
        self.parts
            .iter()
            .all(|typed| name.iter().any(|word| word.starts_with(typed)))
    }

    /// The same without one of these in front, so "go to harbor" finds Harbor.
    pub fn after(&self, openings: &[&str]) -> Self {
        let text = self.text.to_lowercase();
        let rest = openings
            .iter()
            .find_map(|opening| text.strip_prefix(opening)?.strip_prefix(' '));
        Self::new(rest.unwrap_or(&text))
    }

    /// Whether this is said to somebody, and not the name of a file or a line to look for:
    /// it ends with a question mark, or it is three words or more and nothing in it looks
    /// like code.
    pub fn is_sentence(&self) -> bool {
        let looks = ["file", "find", "text", "word", "line", "open", "go"];
        let plain = |c: char| c.is_alphanumeric() || c.is_whitespace() || ",.'’-!%&".contains(c);
        self.text.ends_with('?')
            || (self.text.split_whitespace().count() > 2
                && !self
                    .parts
                    .first()
                    .is_some_and(|first| looks.contains(&first.as_str()))
                && self.text.chars().all(plain))
    }

    /// Whether the name begins with exactly what was typed.
    pub fn begin(&self, name: &str) -> bool {
        name.to_lowercase().starts_with(&self.text.to_lowercase())
    }
}

fn parts(text: &str) -> Vec<String> {
    text.split(|letter: char| !letter.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// What a sentence asks for, as the service understood it. The service doesn't say yet.
pub fn understood(_glance: &Glance) -> Option<Offer> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_letters_find_a_name_and_a_question_finds_none() {
        for (typed, name, fits) in [
            ("op te", "Open a terminal", true),
            ("terminal", "Open a terminal", true),
            ("", "Open a terminal", true),
            ("akash", "akash-surface", true),
            ("surf", "akash-surface", true),
            ("ÜBER", "Über uns", true),
            ("erminal", "Open a terminal", false),
            (
                "why did the terminal stop yesterday?",
                "Open a terminal",
                false,
            ),
        ] {
            assert_eq!(Words::new(typed).fit(name), fits, "{typed:?} in {name:?}");
        }
    }

    #[test]
    fn a_sentence_is_asked_and_a_name_is_looked_for() {
        for (typed, is) in [
            ("kite?", true),
            ("show my mail", true),
            ("what's on today, and who comes", true),
            ("how big is board.rs", true),
            ("board.rs", false),
            ("my mail", false),
            ("find the last kite", false),
            ("Open the last kite", false),
            ("go to line 8", false),
            ("error: no such file", false),
            ("at draw (web/board.js:4:12)", false),
            ("let a = b", false),
            ("", false),
        ] {
            assert_eq!(Words::new(typed).is_sentence(), is, "{typed:?}");
        }
    }

    #[test]
    fn a_name_is_found_with_and_without_the_verb() {
        for (typed, fits) in [
            ("harb", true),
            ("Go to Harbor", true),
            ("open harbor", true),
            ("go", false),
            ("openers", false),
        ] {
            let words = Words::new(typed).after(&["go to", "open"]);
            assert_eq!(words.fit("Harbor"), fits, "{typed:?}");
        }
    }
}
