//! Words in a line, found the way the service finds them.

use super::{hits::Hit, query::Words};

/// How much of a long line goes along with a match, on either side.
const AROUND: usize = 64;

/// Words that are looked for in many lines. Capitals make no difference.
pub struct Wanted {
    letters: Vec<char>,
    whole: bool,
}

fn small(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Wanted {
    pub fn new(words: &Words) -> Self {
        Self {
            letters: words.text.chars().map(small).collect(),
            whole: words.whole,
        }
    }

    /// How many characters a match has.
    pub fn len(&self) -> usize {
        self.letters.len()
    }

    /// Where the words begin in a line, in characters.
    pub fn first_in(&self, line: &str) -> Option<usize> {
        let (first, rest) = self.letters.split_first()?;
        let mut before = None;
        for (count, (at, c)) in line.char_indices().enumerate() {
            if small(c) == *first {
                let mut after = line[at + c.len_utf8()..].chars();
                let fits = rest.iter().all(|c| after.next().map(small) == Some(*c));
                let mut goes_on =
                    || before.is_some_and(in_word) || after.next().is_some_and(in_word);
                if fits && !(self.whole && goes_on()) {
                    return Some(count);
                }
            }
            before = Some(c);
        }
        None
    }

    /// What the service would say about this line. `at` counts from 0.
    pub fn hit(&self, path: &str, at: usize, line: &str) -> Option<Hit> {
        let from = self.first_in(line)?;
        let start = from.saturating_sub(AROUND);
        let snippet = line.chars().skip(start);
        let snippet = snippet.take(from - start + self.len() + AROUND).collect();
        Some(Hit {
            path: path.to_owned(),
            line: at as u32 + 1,
            column: from as u32 + 1,
            length: self.len() as u32,
            snippet,
            from: from - start,
            to: from - start + self.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use akash_proto::{SearchHit, SearchPage, TextSpan};

    use super::super::{
        hits::{Hunt, MOST},
        text::Text,
    };
    use super::*;

    fn words(text: &str, whole: bool) -> Words {
        Words {
            text: text.into(),
            names: false,
            lines: true,
            whole,
        }
    }

    fn begun(text: &str) -> Hunt {
        let mut hunt = Hunt::default();
        hunt.start(words(text, false));
        hunt
    }

    fn found(hunt: &Hunt) -> Vec<(&str, u32, u32)> {
        let hits = hunt.hits.iter();
        hits.map(|hit| (hit.path.as_str(), hit.line, hit.column))
            .collect()
    }

    #[test]
    fn a_draft_is_found_as_it_is_now_and_not_as_it_was_saved() {
        let saved = |path: &str, line| SearchHit::Text {
            path: path.into(),
            line,
            column: 5,
            length: 5,
            snippet: "let board = 1;".into(),
            highlight: TextSpan { start: 4, end: 9 },
        };
        let mut hunt = begun("BOARD");
        hunt.look_in("src/a.rs", &Text::new("// new\n// new\nlet Board = 2;\n"));
        let page = SearchPage {
            matches: vec![saved("src/a.rs", 1), saved("src/b.rs", 1)],
            cursor: None,
            partial: false,
        };
        hunt.take(page, false);
        assert_eq!(found(&hunt), [("src/a.rs", 3, 5), ("src/b.rs", 1, 5)]);
        // One more letter: what was found in the draft before isn't there twice.
        hunt.end();
        hunt.start(words("board =", false));
        hunt.look_in("src/a.rs", &Text::new("let board = 2;\n"));
        hunt.end_names();
        hunt.show_so_far();
        let listed = hunt.listed(&words("board =", false), |_| None);
        let titles: Vec<String> = listed.rows.into_iter().map(|(row, _)| row.title).collect();
        assert_eq!(titles, ["a.rs:1:5", "b.rs:1:5"]);
    }

    #[test]
    fn the_part_of_a_long_line_keeps_the_match_and_its_real_column() {
        let mut hunt = begun("wörter");
        let line = format!("{}WÖRTER{}", "時".repeat(100), "x".repeat(100));
        hunt.look_in("a.txt", &Text::new(&line));
        let hit = &hunt.hits[0];
        assert_eq!((hit.column, hit.length), (101, 6));
        let part: String = hit.snippet.chars().skip(hit.from).take(6).collect();
        assert_eq!(part, "WÖRTER");
        assert_eq!(hit.snippet.chars().count(), 64 + 6 + 64);
    }

    #[test]
    fn whole_words_and_too_many_lines() {
        let whole = Wanted::new(&words("board", true));
        assert_eq!(whole.first_in("dashboard board_size (board)"), Some(22));
        assert_eq!(whole.first_in("dashboard"), None);
        assert_eq!(Wanted::new(&words("", false)).first_in("board"), None);
        let mut hunt = begun("a");
        hunt.look_in("a.txt", &Text::new(&"a\n".repeat(MOST)));
        assert!(hunt.hits.len() == MOST && !hunt.partial);
        hunt.look_in("b.txt", &Text::new(&"a\n".repeat(MOST + 1)));
        assert!(hunt.hits.len() == 2 * MOST && hunt.partial);
    }
}
