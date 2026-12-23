//! What stands in a table: its columns, its rows, and in which order they are shown.

use std::borrow::Cow;

use std::cmp::Ordering;

use crate::world::answers::Way;

/// A name with what is small beside it stays on one line up to this length.
const TOGETHER: usize = 48;

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub name: Cow<'static, str>,
    /// Numbers stand at the right.
    pub number: bool,
    /// The largest or the newest comes first when it is sorted by this.
    pub falling: bool,
}

impl Column {
    pub fn words(name: impl Into<Cow<'static, str>>) -> Self {
        Self {
            name: name.into(),
            number: false,
            falling: false,
        }
    }

    pub fn number(name: impl Into<Cow<'static, str>>) -> Self {
        Self {
            name: name.into(),
            number: true,
            falling: true,
        }
    }

    pub fn time(name: impl Into<Cow<'static, str>>) -> Self {
        Self {
            name: name.into(),
            number: false,
            falling: true,
        }
    }
}

/// One value in a table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cell {
    pub text: String,
    /// What stands small under it: the address of a name, or why a value is missing.
    pub small: Option<String>,
    /// What it is sorted by, where its words would sort wrongly.
    pub order: Option<f64>,
    pub missing: bool,
    pub strong: bool,
    pub voice: Voice,
    /// It waits for the person.
    pub needs: bool,
}

/// How the words of a value are set, so that nobody takes them for AkashOS's own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Voice {
    #[default]
    Plain,
    /// Somebody's own words.
    Said,
    /// As it stands in a file.
    Code,
}

impl Cell {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// A number or a time, which its words would sort wrongly.
    pub fn sorted(text: impl Into<String>, by: f64) -> Self {
        Self {
            order: Some(by),
            ..Self::text(text)
        }
    }

    /// A value nobody has, and why. An empty cell would look like nothing.
    pub fn missing(why: impl Into<String>) -> Self {
        Self {
            missing: true,
            ..Self::text(why)
        }
    }

    pub fn small(mut self, small: Option<String>) -> Self {
        self.small = small;
        self
    }

    pub fn strong(mut self, strong: bool) -> Self {
        self.strong = strong;
        self
    }

    pub fn voice(mut self, voice: Voice) -> Self {
        self.voice = voice;
        self
    }

    pub fn needs(mut self, needs: bool) -> Self {
        self.needs = needs;
        self
    }

    /// The letters of its words, and of what is small beside them.
    pub fn length(&self) -> (usize, usize) {
        let small = self.small.as_deref().unwrap_or_default();
        (self.text.chars().count(), small.chars().count())
    }

    /// Whether what is small finds room next to its words.
    pub fn fits_a_line(&self) -> bool {
        let (text, small) = self.length();
        small == 0 || text + small < TOGETHER
    }

    fn compare(&self, other: &Self) -> Ordering {
        match (self.order, other.order) {
            (Some(a), Some(b)) => a.total_cmp(&b),
            _ => self.text.to_lowercase().cmp(&other.text.to_lowercase()),
        }
    }

    fn holds(&self, words: &str) -> bool {
        let small = self.small.as_deref().unwrap_or_default();
        self.text.to_lowercase().contains(words) || small.to_lowercase().contains(words)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Which record it is.
    pub id: String,
    /// Where its name leads.
    pub way: Option<Way>,
    /// Whether it is done, where somebody can tick it off.
    pub done: Option<bool>,
    pub cells: Vec<Cell>,
}

impl Row {
    /// Whether there is anything to do in it for someone who comes with the keys.
    pub fn stops(&self) -> bool {
        self.way.is_some() || self.done.is_some()
    }
}

/// Which rows are shown, in which order.
pub fn arrange(rows: &[Row], words: &str, sorted: Option<(usize, bool)>) -> Vec<usize> {
    let words = words.trim().to_lowercase();
    let fits = |row: &Row| words.is_empty() || row.cells.iter().any(|cell| cell.holds(&words));
    let mut found: Vec<usize> = (0..rows.len()).filter(|at| fits(&rows[*at])).collect();
    if let Some((column, falling)) = sorted {
        let cell = |at: usize| rows[at].cells.get(column);
        found.sort_by(|a, b| match (cell(*a), cell(*b)) {
            // What isn't known has no place in an order, whichever way it goes.
            (Some(a), Some(b)) if a.missing || b.missing => a.missing.cmp(&b.missing),
            (Some(a), Some(b)) if falling => b.compare(a),
            (Some(a), Some(b)) => a.compare(b),
            (a, b) => b.is_some().cmp(&a.is_some()),
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<Row> {
        [
            ("main", Some(3.0)),
            ("fix/tests", None),
            ("Docs", Some(12.0)),
        ]
        .into_iter()
        .map(|(name, ahead)| Row {
            id: name.into(),
            way: None,
            done: None,
            cells: vec![
                Cell::text(name),
                match ahead {
                    Some(ahead) => Cell::sorted(ahead.to_string(), ahead),
                    None => Cell::missing("its folder is locked"),
                },
            ],
        })
        .collect()
    }

    #[test]
    fn what_is_missing_comes_last_both_ways() {
        assert_eq!(arrange(&rows(), "", None), [0, 1, 2]);
        assert_eq!(arrange(&rows(), "", Some((1, true))), [2, 0, 1]);
        assert_eq!(arrange(&rows(), "", Some((1, false))), [0, 2, 1]);
        assert_eq!(arrange(&rows(), "", Some((0, false))), [2, 1, 0]);
    }

    #[test]
    fn a_row_is_found_by_what_is_said_about_it() {
        assert_eq!(arrange(&rows(), " LOCKED ", None), [1]);
        assert_eq!(arrange(&rows(), "doc", None), [2]);
        assert!(arrange(&rows(), "nothing like it", None).is_empty());
    }
}
