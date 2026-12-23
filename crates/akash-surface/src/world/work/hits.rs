//! What the list shows for some words, out of everything a search has found so far.

use std::cmp::Reverse;

use akash_proto::{SearchHit, SearchPage};

use super::{
    super::areas::{Row, grouped},
    query::Words,
    text::{Target, Text},
    wanted::Wanted,
};

/// A file whose name fits.
#[derive(Debug, Clone, PartialEq)]
pub struct Name {
    pub path: String,
    pub private: bool,
    /// How well it fits, counted as the service does.
    pub score: u8,
}

/// A line with a match.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub path: String,
    pub line: u32,
    pub column: u32,
    pub length: u32,
    pub snippet: String,
    /// The match in the snippet, in characters.
    pub from: usize,
    pub to: usize,
}

/// Where a row leads.
#[derive(Debug, Clone, PartialEq)]
pub struct Goal {
    pub path: String,
    pub target: Option<Target>,
}

/// What a search has found. What an earlier one left behind goes on for as long as it fits
/// the new words, so every letter shows what it did before the service has answered.
#[derive(Debug, Clone, Default)]
pub struct Hunt {
    pub words: Option<Words>,
    pub names: Vec<Name>,
    pub hits: Vec<Hit>,
    /// Files with something typed that isn't saved. The service only knows what is saved, so
    /// the lines it finds in them don't count.
    drafts: Vec<String>,
    earlier: (Vec<Name>, Vec<Hit>),
    /// It has only just begun. Rows that came in one by one would move under the eye, so
    /// new ones wait until they fill the list or all are there.
    early: bool,
    names_done: bool,
    done: bool,
    /// The service couldn't look everywhere, or stopped at its limit.
    pub partial: bool,
    /// What it said instead of an answer.
    pub trouble: Option<String>,
}

pub struct Listed {
    pub rows: Vec<(Row, Goal)>,
    pub names: usize,
    pub lines: usize,
}

/// The words are in the name, or in its folder. Below that they are only similar.
const IN_NAME: u8 = 90;
const IN_PATH: u8 = 85;
const SIMILAR: u8 = 65;
/// Similar names only help when there is little else.
const FEW: usize = 5;
/// Among names alone, one that fits far worse than the best is only in the way.
const FAR: u8 = 10;

/// The service finds no more lines than this in all files together, and here one draft
/// doesn't add more either.
pub const MOST: usize = 512;

/// How many characters of a line show before a match, and after it.
const BEFORE: usize = 24;
const AFTER: usize = 100;

impl Hunt {
    pub fn start(&mut self, words: Words) {
        *self = Self {
            earlier: (self.names_for(&words), self.hits_for(&words)),
            words: Some(words),
            early: true,
            ..Self::default()
        };
    }

    /// Looks through a file as it stands in the window, with what isn't saved. Its lines may
    /// have moved, so nothing else that is known about them holds.
    pub fn look_in(&mut self, path: &str, text: &Text) {
        let Some(wanted) = self.words.as_ref().map(Wanted::new) else {
            return;
        };
        let lines = text.lines().iter().enumerate();
        let mut hits = lines.filter_map(|(at, line)| wanted.hit(path, at, &line.text));
        self.hits.extend(hits.by_ref().take(MOST));
        self.partial |= hits.next().is_some();
        self.earlier.1.retain(|hit| hit.path != path);
        self.drafts.push(path.to_owned());
    }

    /// Takes in what the service found. `again` if its pages come once more.
    pub fn take(&mut self, page: SearchPage, again: bool) {
        self.partial |= page.partial;
        for hit in page.matches {
            match hit {
                SearchHit::Name {
                    path,
                    private,
                    score,
                    ..
                } => {
                    let name = Name {
                        path,
                        private,
                        score,
                    };
                    if !(again && self.names.contains(&name)) {
                        self.names.push(name);
                    }
                }
                SearchHit::Text { path, .. } if self.drafts.contains(&path) => {}
                SearchHit::Text {
                    path,
                    line,
                    column,
                    length,
                    snippet,
                    highlight,
                } => {
                    let hit = Hit {
                        path,
                        line,
                        column,
                        length,
                        snippet,
                        from: highlight.start as usize,
                        to: highlight.end as usize,
                    };
                    if !(again && self.hits.contains(&hit)) {
                        self.hits.push(hit);
                    }
                }
            }
        }
    }

    /// It takes longer than anyone should wait without seeing something.
    pub fn show_so_far(&mut self) {
        self.early = false;
    }

    pub fn is_early(&self) -> bool {
        self.early && !self.done
    }

    /// Every name is there, so what was found earlier doesn't count any more.
    pub fn end_names(&mut self) {
        self.names_done = true;
        self.earlier.0.clear();
    }

    /// Everything is there.
    pub fn end(&mut self) {
        self.end_names();
        self.done = true;
        self.earlier.1.clear();
    }

    pub fn is_for(&self, words: &Words) -> bool {
        self.words.as_ref() == Some(words)
    }

    /// Whether these words have been looked for everywhere.
    pub fn has_ended(&self, words: &Words) -> bool {
        self.is_for(words) && self.done
    }

    /// The names that fit, the best first.
    fn names_for(&self, words: &Words) -> Vec<Name> {
        if !words.names {
            return Vec::new();
        }
        let still = |name: &Name| {
            let score = score(&name.path, &words.text)?;
            Some(Name {
                score,
                ..name.clone()
            })
        };
        // A better name can still come, and it would push the others down.
        let waits = self.early && !self.names_done;
        let mut names: Vec<Name> = if self.is_for(words) {
            if waits {
                Vec::new()
            } else {
                self.names.clone()
            }
        } else {
            self.names.iter().filter_map(still).collect()
        };
        for name in self.earlier.0.iter().filter_map(still) {
            if !names.iter().any(|known| known.path == name.path) {
                names.push(name);
            }
        }
        names.sort_by(|a, b| {
            let order = |name: &Name| (Reverse(name.score), name.path.len());
            order(a).cmp(&order(b)).then_with(|| a.path.cmp(&b.path))
        });
        names
    }

    fn hits_for(&self, words: &Words) -> Vec<Hit> {
        if !words.lines {
            return Vec::new();
        }
        let still = |hit: &Hit| again(hit, words);
        let waits = self.is_early() && self.hits.len() < FEW;
        let mut hits: Vec<Hit> = if self.is_for(words) {
            if waits { Vec::new() } else { self.hits.clone() }
        } else {
            self.hits.iter().filter_map(still).collect()
        };
        for hit in self.earlier.1.iter().filter_map(still) {
            let same = |known: &Hit| known.path == hit.path && known.line == hit.line;
            if !hits.iter().any(same) {
                hits.push(hit);
            }
        }
        // One row for a line, however often the words are in it.
        hits.dedup_by(|next, last| next.path == last.path && next.line == last.line);
        hits
    }

    /// The rows for these words. `known` says something about a file by its path.
    pub fn listed(&self, words: &Words, known: impl Fn(&Name) -> Option<String>) -> Listed {
        let mut names = self.names_for(words);
        let named = |name: &Name| {
            let about = known(name).map(|about| (about, false));
            let row = row(&name.path, "", about.into_iter().collect());
            let goal = Goal {
                path: name.path.clone(),
                target: None,
            };
            (row, goal)
        };
        if !words.lines {
            let best = names.first().map_or(0, |name| name.score);
            names.retain(|name| name.score + FAR >= best);
            return Listed {
                rows: names.iter().map(named).collect(),
                names: names.len(),
                lines: 0,
            };
        }
        // Someone who writes a slash means the path.
        let sure = if words.text.contains('/') {
            IN_PATH
        } else {
            IN_NAME
        };
        let (sure, others) = names.split_at(names.partition_point(|name| name.score >= sure));
        let (in_path, similar) =
            others.split_at(others.partition_point(|name| name.score >= IN_PATH));
        let mut rows: Vec<_> = sure.iter().map(named).collect();
        let hits = self.hits_for(words);
        rows.extend(hits.iter().map(lined));
        rows.extend(in_path.iter().map(named));
        if self.has_ended(words) {
            let room = FEW.saturating_sub(rows.len());
            let similar = similar.iter().filter(|name| name.score >= SIMILAR);
            rows.extend(similar.take(room).map(named));
        }
        Listed {
            names: rows.len() - hits.len(),
            lines: hits.len(),
            rows,
        }
    }
}

impl Listed {
    pub fn line(&self) -> String {
        let names = match self.names {
            1 => "1 file name".to_owned(),
            count => format!("{} file names", grouped(count)),
        };
        let lines = match self.lines {
            1 => "1 matching line".to_owned(),
            count => format!("{} matching lines", grouped(count)),
        };
        match (self.names, self.lines) {
            (_, 0) => names,
            (0, _) => lines,
            _ => format!("{names} · {lines}"),
        }
    }
}

/// `src/` and `board.rs`.
fn parts(path: &str) -> (&str, &str) {
    path.split_at(path.rfind('/').map_or(0, |slash| slash + 1))
}

/// A row for a file. `at` is what follows its name, like `:8:21`.
pub fn row(path: &str, at: &str, about: Vec<(String, bool)>) -> Row {
    let (folder, name) = parts(path);
    Row {
        folder: folder.to_owned(),
        title: format!("{name}{at}"),
        about,
    }
}

fn lined(hit: &Hit) -> (Row, Goal) {
    let at = format!(":{}:{}", hit.line, hit.column);
    let goal = Goal {
        path: hit.path.clone(),
        target: Some(Target {
            line: hit.line,
            column: Some(hit.column),
            length: hit.length,
        }),
    };
    (
        row(&hit.path, &at, cut(&hit.snippet, hit.from, hit.to)),
        goal,
    )
}

/// The part of a line around the characters that are meant, which are marked.
pub fn cut(line: &str, from: usize, to: usize) -> Vec<(String, bool)> {
    let letters: Vec<char> = line
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let from = from.min(letters.len());
    let to = to.clamp(from, letters.len());
    let indent = letters[..from]
        .iter()
        .take_while(|c| c.is_whitespace())
        .count();
    let start = indent.max(from.saturating_sub(BEFORE));
    let end = letters.len().min(to + AFTER);
    let piece = |part: &[char]| part.iter().collect::<String>();
    let mut before = piece(&letters[start..from]);
    if start > indent {
        before.insert_str(0, "... ");
    }
    let mut after = piece(&letters[to..end]);
    if end < letters.len() {
        after.push_str(" ...");
    }
    [
        (before, false),
        (piece(&letters[from..to]), true),
        (after, false),
    ]
    .into_iter()
    .filter(|(text, _)| !text.is_empty())
    .collect()
}

/// How well a name fits, for what was found with other words. The service also knows typing
/// errors, and it has the last word.
fn score(path: &str, words: &str) -> Option<u8> {
    let (path, words) = (path.to_lowercase(), words.to_lowercase());
    let (_, name) = parts(&path);
    let mut letters = name.chars();
    if name == words {
        Some(100)
    } else if name.starts_with(&words) {
        Some(95)
    } else if name.contains(&words) {
        Some(IN_NAME)
    } else if path.contains(&words) {
        Some(IN_PATH)
    } else if words.chars().all(|letter| letters.any(|c| c == letter)) {
        Some(75)
    } else {
        None
    }
}

/// The line that was found, if it has the new words too.
fn again(hit: &Hit, words: &Words) -> Option<Hit> {
    let wanted = Wanted::new(words);
    let from = wanted.first_in(&hit.snippet)?;
    let column = i64::from(hit.column) + from as i64 - hit.from as i64;
    Some(Hit {
        column: u32::try_from(column).unwrap_or(1).max(1),
        length: wanted.len() as u32,
        from,
        to: from + wanted.len(),
        ..hit.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Words {
        Words {
            text: text.into(),
            names: true,
            lines: true,
            whole: false,
        }
    }

    fn name(path: &str, score: u8) -> Name {
        Name {
            path: path.into(),
            private: false,
            score,
        }
    }

    fn hit(path: &str, line: u32, snippet: &str, found: &str) -> Hit {
        let from = snippet[..snippet.find(found).unwrap()].chars().count();
        Hit {
            path: path.into(),
            line,
            column: from as u32 + 1,
            length: found.chars().count() as u32,
            snippet: snippet.into(),
            from,
            to: from + found.chars().count(),
        }
    }

    fn titles(hunt: &Hunt, words: &Words) -> Vec<String> {
        let listed = hunt.listed(words, |_| None);
        listed.rows.into_iter().map(|(row, _)| row.title).collect()
    }

    fn found(text: &str, names: Vec<Name>, hits: Vec<Hit>) -> Hunt {
        Hunt {
            words: Some(words(text)),
            names,
            hits,
            names_done: true,
            done: true,
            ..Hunt::default()
        }
    }

    #[test]
    fn names_come_first_then_lines_then_folders() {
        let hunt = found(
            "board",
            vec![
                name("board/readme.md", 85),
                name("web/keyboard.js", 90),
                name("src/deep/board.rs", 95),
                name("src/board.rs", 95),
                name("src/bored.rs", 65),
            ],
            vec![
                hit("src/main.rs", 3, "let board = read();", "board"),
                hit("src/main.rs", 3, "let board = read();", "board"),
                hit("src/main.rs", 9, "show(board)", "board"),
            ],
        );
        let rows = titles(&hunt, &words("board"));
        assert_eq!(
            rows,
            [
                "board.rs",
                "board.rs",
                "keyboard.js",
                "main.rs:3:5",
                "main.rs:9:6",
                "readme.md"
            ]
        );
        let listed = hunt.listed(&words("board"), |_| None);
        assert_eq!(listed.line(), "4 file names · 2 matching lines");
        assert_eq!(listed.rows[0].1.path, "src/board.rs");
    }

    #[test]
    fn a_typing_error_only_shows_when_there_is_little_else() {
        let hunt = found("baord", vec![name("src/board.rs", 65)], Vec::new());
        assert_eq!(titles(&hunt, &words("baord")), ["board.rs"]);
        let mut looking = hunt.clone();
        looking.done = false;
        assert!(titles(&looking, &words("baord")).is_empty());
        let only_names = Words {
            lines: false,
            ..words("baord")
        };
        let hunt = Hunt {
            words: Some(only_names.clone()),
            ..hunt
        };
        assert_eq!(titles(&hunt, &only_names), ["board.rs"]);
    }

    #[test]
    fn among_names_alone_only_the_good_ones_show() {
        let only_names = Words {
            lines: false,
            ..words("timeta")
        };
        let names = vec![
            name("src/terminal.rs", 55),
            name("src/timetable.rs", 95),
            name("timetables/readme.md", 85),
        ];
        let hunt = Hunt {
            words: Some(only_names.clone()),
            ..found("timeta", names, Vec::new())
        };
        assert_eq!(titles(&hunt, &only_names), ["timetable.rs", "readme.md"]);
    }

    #[test]
    fn earlier_rows_stay_while_they_fit_and_the_new_ones_replace_them() {
        let mut hunt = found(
            "bo",
            vec![name("src/board.rs", 95), name("src/box.rs", 95)],
            vec![hit("src/main.rs", 3, "    let board = Box::new(1);", "bo")],
        );
        let next = words("boa");
        // Before the search has even begun.
        assert_eq!(titles(&hunt, &next), ["board.rs", "main.rs:3:9"]);
        hunt.start(next.clone());
        assert_eq!(titles(&hunt, &next), ["board.rs", "main.rs:3:9"]);
        hunt.names.push(name("web/board.js", 95));
        assert_eq!(titles(&hunt, &next), ["board.rs", "main.rs:3:9"]);
        hunt.end_names();
        assert_eq!(titles(&hunt, &next), ["board.js", "main.rs:3:9"]);
        hunt.end();
        assert_eq!(titles(&hunt, &next), ["board.js"]);
        // Letters taken away again: what is known still fits.
        assert_eq!(titles(&hunt, &words("bo")), ["board.js"]);
    }

    #[test]
    fn rows_come_together_unless_it_takes_long() {
        let words = words("board");
        let line = |line| hit("src/main.rs", line, "show(board)", "board");
        let begun = |lines: std::ops::Range<u32>| {
            let mut hunt = Hunt::default();
            hunt.start(words.clone());
            hunt.end_names();
            hunt.hits.extend(lines.map(line));
            hunt
        };
        assert!(titles(&begun(1..5), &words).is_empty());
        assert_eq!(titles(&begun(1..6), &words).len(), 5);
        let mut slow = begun(1..3);
        slow.show_so_far();
        assert_eq!(titles(&slow, &words).len(), 2);
        let mut all = begun(1..3);
        all.end();
        assert_eq!(titles(&all, &words).len(), 2);
    }

    #[test]
    fn a_slash_means_the_path() {
        let hunt = found(
            "src/bo",
            vec![name("src/board.rs", 85)],
            vec![hit("README.md", 2, "see src/board.rs", "src/bo")],
        );
        assert_eq!(
            titles(&hunt, &words("src/bo")),
            ["board.rs", "README.md:2:5"]
        );
    }

    #[test]
    fn a_line_is_cut_around_its_match() {
        let text = |parts: Vec<(String, bool)>| {
            parts
                .into_iter()
                .map(|(text, marked)| if marked { format!("[{text}]") } else { text })
                .collect::<String>()
        };
        assert_eq!(text(cut("    let board = 1;", 8, 13)), "let [board] = 1;");
        let long = format!("{}board{}", "x".repeat(50), "y".repeat(200));
        let shown = text(cut(&long, 50, 55));
        assert_eq!(
            shown,
            format!("... {}[board]{} ...", "x".repeat(24), "y".repeat(100))
        );
        assert_eq!(text(cut("時刻 board", 3, 99)), "時刻 [board]");
        assert_eq!(text(cut("", 3, 9)), "");
    }

    #[test]
    fn whole_words_stay_whole() {
        let whole = Words {
            whole: true,
            names: false,
            ..words("board")
        };
        let hit = hit("src/main.rs", 1, "dashboard board_size board", "dash");
        assert_eq!(again(&hit, &whole).unwrap().column, 22);
    }
}
