//! How a few projects share the window: how many stand side by side, and for how much of what
//! goes on in them each has room.
//!
//! Text keeps its size in a larger window, so there are more projects in a row there, and
//! more lines about each of them.

use super::super::layout::Room;

/// One more stands beside the others as soon as each still has this much, in letters.
const CARD: f64 = 32.0;
const MOST_ACROSS: usize = 6;
/// The same for one of many, which is told in a sentence.
const COLUMN: f64 = 29.0;
/// Between two cards, in pixels.
const BETWEEN: f64 = 40.0;
/// A line about what goes on, in pixels, however large its letters are.
const LINE: f64 = 32.0;
/// Some sentences take two lines more than most.
const SPARE: f64 = 40.0;
/// With fewer lines than this for everybody, the first row gets them, and what stands below
/// it is told in one.
const ENOUGH: usize = 4;
/// The name of a quiet project among many, in pixels.
const NAME: f64 = 56.0;

/// What one project gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Share {
    /// This many columns of the sheet.
    pub span: usize,
    /// So many files that changed, and half as many commits.
    pub lines: usize,
    /// Every answer to its question, or only the suggested one.
    pub answers: bool,
    /// One line about what goes on, below the first row.
    pub plain: bool,
}

/// What all of them get. The cards of a shorter row are wider.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shares {
    rows: Vec<usize>,
    /// In the first row, and in the ones below it.
    lines: [usize; 2],
    answers: bool,
    plain: bool,
}

impl Shares {
    /// For so many projects in this window. The desk has a card like theirs while something
    /// lies on it, and is always the last.
    pub fn new(projects: usize, desk: bool, room: &Room, text: f64) -> Self {
        let alone = projects < 3;
        let mut rows = deal(projects + usize::from(desk && !alone), cards(room, text));
        let height = height(room, text);
        let (first, below) = (first(text), 2.8 * text + 110.0);
        let more = rows.len().saturating_sub(1) as f64;
        let each = fitting(height / (more + 1.0) - first, if alone { 20 } else { 12 });
        let lines = if more == 0.0 || alone || each >= ENOUGH || rows == [2, 2] {
            [each.max(3); 2]
        } else {
            [fitting(height - more * below - first, 6).max(3), 1]
        };
        if desk && alone {
            // It stands below them, as wide as one of theirs.
            rows.push(rows.last().copied().unwrap_or(1));
        }
        Self {
            rows,
            lines,
            answers: alone,
            plain: lines[1] == 1,
        }
    }

    /// For those that matter now, above so many rows with the names of the others. There is
    /// none for a window without room for what goes on in all of them.
    pub fn above(names: usize, projects: usize, room: &Room, text: f64) -> Option<Self> {
        let rows = deal(projects, cards(room, text));
        let height = height(room, text) - names as f64 * NAME - BETWEEN;
        let each = fitting(height / rows.len().max(1) as f64 - first(text), 12);
        (projects > 0 && each > 1).then_some(Self {
            rows,
            lines: [each; 2],
            answers: projects < 3,
            plain: false,
        })
    }

    /// The sheet is divided into this many columns, so that every row ends where it does.
    pub fn columns(&self) -> usize {
        self.rows.iter().copied().fold(1, common)
    }

    /// For the card at this place, in the order one reads them.
    pub fn of(&self, at: usize) -> Share {
        let mut end = 0;
        let row = self.rows.iter().position(|cards| {
            end += cards;
            at < end
        });
        let row = row.unwrap_or(self.rows.len().saturating_sub(1));
        Share {
            span: self.columns() / self.rows.get(row).copied().unwrap_or(1),
            lines: self.lines[row.min(1)],
            answers: self.answers,
            plain: self.plain && row > 0,
        }
    }
}

/// How many cards with what goes on stand side by side.
fn cards(room: &Room, text: f64) -> usize {
    match room.sky.w / text {
        narrow if narrow < 40.0 => 1,
        narrow if narrow < 57.0 => 2,
        _ => (((room.size().w + BETWEEN) / text / CARD) as usize).clamp(3, MOST_ACROSS),
    }
}

/// What is left for them below the title.
fn height(room: &Room, text: f64) -> f64 {
    room.size().h - 3.6 * text - SPARE
}

/// A card before its first line, with its headings.
fn first(text: f64) -> f64 {
    5.0 * text + 120.0
}

/// How many of many projects stand side by side, each with its sentence.
pub fn across(room: &Room, text: f64) -> usize {
    (((room.size().w + BETWEEN) / text / COLUMN) as usize).clamp(3, 7)
}

/// As even as it goes, and the first rows have one more.
fn deal(cards: usize, across: usize) -> Vec<usize> {
    let rows = cards.div_ceil(across);
    let row = |at| cards / rows + usize::from(at < cards % rows);
    (0..rows).map(row).collect()
}

/// How many files fit in this height together with half as many commits.
fn fitting(height: f64, most: usize) -> usize {
    let fits = |files: &usize| (files + (files / 2).max(1)) as f64 * LINE <= height;
    (1..=most).rev().find(fits).unwrap_or(0)
}

/// The least number both go into.
fn common(a: usize, b: usize) -> usize {
    let (mut one, mut other) = (a, b);
    while other != 0 {
        (one, other) = (other, one % other);
    }
    a / one * b
}

#[cfg(test)]
mod tests {
    use akash_space::Size;

    use super::*;

    fn window(w: f64, h: f64) -> Room {
        let rail = (h * 0.091).min(82.0);
        let sky = Size {
            w,
            h: h - 2.0 * rail,
        };
        Room {
            sky,
            code_size: 15.0,
        }
    }

    fn rows(projects: usize, (w, h): (f64, f64), text: f64) -> Vec<usize> {
        Shares::new(projects, false, &window(w, h), text).rows
    }

    #[test]
    fn a_wider_window_has_more_projects_side_by_side() {
        for small in [(1280.0, 720.0), (1440.0, 900.0), (1920.0, 1080.0)] {
            assert_eq!(rows(4, small, 15.0), [2, 2]);
            assert_eq!(rows(5, small, 15.0), [3, 2]);
            assert_eq!(rows(8, small, 15.0), [3, 3, 2]);
        }
        assert_eq!(rows(5, (2560.0, 1440.0), 15.0), [5]);
        assert_eq!(rows(7, (3440.0, 1440.0), 15.0), [4, 3]);
        assert_eq!(rows(9, (3440.0, 1440.0), 15.0), [5, 4]);
        assert_eq!(rows(5, (3440.0, 1440.0), 22.0), [3, 2]);
        assert_eq!(rows(3, (1000.0, 700.0), 22.0), [2, 1]);
    }

    #[test]
    fn many_projects_use_more_columns_in_a_wider_window() {
        let columns = |w, h, text| across(&window(w, h), text);
        assert_eq!(columns(1280.0, 720.0, 15.0), 3);
        assert_eq!(columns(1440.0, 900.0, 15.0), 3);
        assert_eq!(columns(1920.0, 1080.0, 15.0), 4);
        assert_eq!(columns(3440.0, 1440.0, 15.0), 7);
        assert_eq!(columns(3440.0, 1440.0, 22.0), 5);
    }

    #[test]
    fn those_that_matter_among_many_are_told_where_there_is_room() {
        let lines = |names, projects, (w, h)| {
            let shares = Shares::above(names, projects, &window(w, h), 15.0);
            shares.map(|shares| (shares.rows.clone(), shares.of(0).lines))
        };
        assert_eq!(lines(3, 10, (3440.0, 1440.0)), Some((vec![5, 5], 5)));
        assert_eq!(lines(7, 10, (1920.0, 1080.0)), None);
        assert_eq!(lines(2, 3, (1440.0, 900.0)), Some((vec![3], 5)));
        assert_eq!(lines(9, 0, (3440.0, 1440.0)), None);
    }

    #[test]
    fn a_larger_window_tells_more_about_each_project() {
        let lines = |projects, (w, h)| {
            let shares = Shares::new(projects, false, &window(w, h), 15.0);
            [0, projects - 1].map(|at| shares.of(at).lines)
        };
        assert_eq!(lines(5, (1280.0, 720.0)), [3, 1]);
        assert_eq!(lines(4, (1440.0, 900.0)), [3, 3]);
        assert_eq!(lines(5, (1920.0, 1080.0)), [4, 4]);
        assert_eq!(lines(5, (3440.0, 1440.0)), [12, 12]);
        assert!(lines(1, (3440.0, 1440.0)) > lines(1, (1280.0, 720.0)));
    }

    #[test]
    fn every_row_ends_at_the_same_edge() {
        for projects in 1..10 {
            for desk in [false, true] {
                for size in [(800.0, 600.0), (1440.0, 900.0), (3440.0, 1440.0)] {
                    let shares = Shares::new(projects, desk, &window(size.0, size.1), 15.0);
                    let mut at = 0;
                    for cards in shares.rows.clone() {
                        let spans = (at..at + cards).map(|at| shares.of(at).span);
                        assert_eq!(spans.sum::<usize>(), shares.columns());
                        at += cards;
                    }
                    assert!(at >= projects + usize::from(desk));
                }
            }
        }
    }
}
