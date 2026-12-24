//! A line that a compiler or a test printed, looked up in the files of the project.

use std::rc::Rc;

use super::{
    super::areas::{Row, grouped},
    hits::{Goal, cut, row},
    query::{Printed, inside},
    text::{Target, Text, characters},
};

/// Why the service doesn't give a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    /// `None` if the service couldn't be reached.
    pub status: Option<u16>,
    pub message: String,
}

/// What was read of the project while somebody writes.
#[derive(Default)]
pub struct Known {
    pub files: Vec<(String, Result<Rc<Text>, Refusal>)>,
    /// The files with a name, whatever their folder.
    pub names: Vec<(String, Result<Vec<String>, Refusal>)>,
}

pub enum Verdict {
    /// This file has to be read before anything can be said.
    Read(String),
    /// So has the list of files with this name.
    Names(String),
    /// No such file. It wasn't a line after all, so these are words to look for.
    Words,
    Says {
        line: String,
        rows: Vec<(Row, Goal)>,
    },
}

impl Known {
    fn file(&self, path: &str) -> Option<&Result<Rc<Text>, Refusal>> {
        let known = self.files.iter().find(|(known, _)| known == path);
        known.map(|(_, file)| file)
    }
}

fn says(line: impl Into<String>) -> Verdict {
    Verdict::Says {
        line: line.into(),
        rows: Vec::new(),
    }
}

/// What to say about a printed line. `current` is the file someone is in.
pub fn judge(printed: &Printed, current: Option<&str>, project: &str, known: &Known) -> Verdict {
    let target = Target {
        line: printed.line,
        column: printed.column,
        length: 0,
    };
    let path = printed.path.as_deref();
    let (path, text) = match resolve(path, printed.sure, target, current, project, known) {
        Ok(found) => found,
        Err(verdict) => return verdict,
    };
    let line = printed.line as usize;
    let anyway = |line: String| Verdict::Says {
        line,
        rows: vec![(
            row(&path, "", vec![("Open without jumping".into(), false)]),
            Goal {
                path: path.clone(),
                target: None,
            },
        )],
    };
    // The caret can stand behind the last line break, and tools point there.
    let last = text.lines().len().max(1);
    if line == 0 || line > last {
        let last = grouped(last);
        return anyway(format!(
            "No line {}. {path} ends at line {last}.",
            printed.line
        ));
    }
    let own = text.line(line - 1);
    let long = characters(own, usize::MAX);
    if let Some(column) = printed
        .column
        .filter(|column| *column == 0 || *column as usize > long + 1)
    {
        let long = quantity(long, "character");
        return anyway(format!("No column {column}. Line {line} has {long}."));
    }
    let at = match printed.column {
        Some(column) => format!(":{line}:{column}"),
        None => format!(":{line}"),
    };
    let about = match printed.column {
        Some(column) => cut(own, column as usize - 1, column as usize - 1),
        None => cut(own.trim_start(), 0, 0),
    };
    Verdict::Says {
        line: "Location in the current copy".into(),
        rows: vec![(
            row(&path, &at, about),
            Goal {
                path,
                target: Some(target),
            },
        )],
    }
}

/// What to say while the line is still to come: `src/board.rs:`.
pub fn judge_file(path: &str, current: Option<&str>, project: &str, known: &Known) -> Verdict {
    let target = Target {
        line: 1,
        column: None,
        length: 0,
    };
    match resolve(Some(path), true, target, current, project, known) {
        Ok((path, text)) if text.is_empty() => Verdict::Says {
            line: format!("{path} is empty."),
            rows: vec![(row(&path, "", Vec::new()), Goal { path, target: None })],
        },
        Ok((_, text)) => says(format!(
            "Enter a line from 1 to {}, optionally followed by :column.",
            grouped(text.lines().len())
        )),
        Err(verdict) => verdict,
    }
}

/// The one file that is meant, or what to say or read first.
fn resolve(
    path: Option<&str>,
    sure: bool,
    target: Target,
    current: Option<&str>,
    project: &str,
    known: &Known,
) -> Result<(String, Rc<Text>), Verdict> {
    let Some(path) = path.or(current) else {
        return Err(says(
            "No file is open. Type its name before the line, like board.rs:8.",
        ));
    };
    let is_there = |path: &str| match known.file(path) {
        None => Err(Verdict::Read(path.to_owned())),
        Some(Ok(text)) => Ok(Some((path.to_owned(), text.clone()))),
        Some(Err(refusal)) if refusal.status == Some(404) => Ok(None),
        Some(Err(refusal)) => Err(Verdict::Says {
            line: refusal.message.clone(),
            rows: vec![(
                row(path, "", Vec::new()),
                Goal {
                    path: path.to_owned(),
                    target: Some(target),
                },
            )],
        }),
    };
    let paths = inside(path, project);
    if paths.is_empty() {
        return Err(says(format!(
            "Outside {project}. Only this folder is available."
        )));
    }
    for path in &paths {
        if let Some(found) = is_there(path)? {
            return Ok(found);
        }
    }
    // Tools often print only the end of a path.
    let name = path.rsplit('/').next().unwrap_or(path);
    let Some((_, files)) = known.names.iter().find(|(known, _)| known == name) else {
        return Err(Verdict::Names(name.to_owned()));
    };
    let files = files
        .as_ref()
        .map_err(|refusal| says(refusal.message.clone()))?;
    let ends = |file: &&String| {
        let file = format!("/{}", file.to_lowercase());
        paths
            .iter()
            .any(|path| file.ends_with(&format!("/{}", path.to_lowercase())))
    };
    let files: Vec<&String> = files.iter().filter(ends).collect();
    match files[..] {
        [] if sure => Err(says(format!(
            "No {path} in this copy. Check the path or branch."
        ))),
        [] => Err(Verdict::Words),
        [file] => is_there(file)?.ok_or_else(|| says(format!("No {file} in this copy any more."))),
        _ => Err(Verdict::Says {
            line: "More than one file has this name. Choose a path.".into(),
            rows: files
                .into_iter()
                .map(|file| {
                    let goal = Goal {
                        path: file.clone(),
                        target: Some(target),
                    };
                    (row(file, "", Vec::new()), goal)
                })
                .collect(),
        }),
    }
}

/// "1 line" or "20,000 lines".
pub fn quantity(count: usize, what: &str) -> String {
    match count {
        1 => format!("1 {what}"),
        _ => format!("{} {what}s", grouped(count)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(files: &[(&str, &str)], names: &[(&str, &[&str])]) -> Known {
        Known {
            files: files
                .iter()
                .map(|(path, text)| {
                    let missing = Refusal {
                        status: Some(404),
                        message: "Not here".into(),
                    };
                    let file = match *text {
                        "-" => Err(missing),
                        text => Ok(Rc::new(Text::new(text))),
                    };
                    (path.to_string(), file)
                })
                .collect(),
            names: names
                .iter()
                .map(|(name, paths)| {
                    let paths = paths.iter().map(|path| path.to_string()).collect();
                    (name.to_string(), Ok(paths))
                })
                .collect(),
        }
    }

    fn printed(path: Option<&str>, line: u32, column: Option<u32>) -> Printed {
        Printed {
            path: path.map(str::to_owned),
            line,
            column,
            sure: true,
        }
    }

    fn told(verdict: Verdict) -> String {
        match verdict {
            Verdict::Read(path) => format!("read {path}"),
            Verdict::Names(name) => format!("names {name}"),
            Verdict::Words => "words".into(),
            Verdict::Says { line, rows } => rows.into_iter().fold(line, |all, (row, goal)| {
                let about: String = row.about.iter().map(|(text, _)| &**text).collect();
                format!(
                    "{all} | {}{} {about} -> {}{}",
                    row.folder,
                    row.title,
                    goal.path,
                    goal.target
                        .map_or(String::new(), |target| format!(":{}", target.line))
                )
            }),
        }
    }

    #[test]
    fn a_printed_line_leads_to_its_text() {
        let line = printed(Some("src/board.rs"), 2, Some(5));
        assert_eq!(
            told(judge(&line, None, "crossing", &Known::default())),
            "read src/board.rs"
        );
        let known = known(&[("src/board.rs", "one\n  two three\n")], &[]);
        assert_eq!(
            told(judge(&line, None, "crossing", &known)),
            "Location in the current copy | src/board.rs:2:5 two three -> src/board.rs:2"
        );
        let here = printed(None, 1, None);
        assert_eq!(
            told(judge(&here, Some("src/board.rs"), "crossing", &known)),
            "Location in the current copy | src/board.rs:1 one -> src/board.rs:1"
        );
        assert!(told(judge(&here, None, "crossing", &known)).starts_with("No file is open."));
    }

    #[test]
    fn what_isnt_there_is_said_and_the_file_still_opens() {
        let known = known(&[("a.rs", "one\ntwo"), ("empty", "")], &[]);
        let said = |line, column| {
            told(judge(
                &printed(Some("a.rs"), line, column),
                None,
                "p",
                &known,
            ))
        };
        assert_eq!(
            said(9, None),
            "No line 9. a.rs ends at line 2. | a.rs Open without jumping -> a.rs"
        );
        assert_eq!(
            said(2, Some(9)),
            "No column 9. Line 2 has 3 characters. | a.rs Open without jumping -> a.rs"
        );
        // Behind the last character is still a place.
        assert!(said(2, Some(4)).starts_with("Location"));
        assert!(said(0, None).starts_with("No line 0."));
        assert_eq!(
            told(judge_file("a.rs", None, "p", &known)),
            "Enter a line from 1 to 2, optionally followed by :column."
        );
        assert_eq!(
            told(judge_file("empty", None, "p", &known)),
            "empty is empty. | empty  -> empty"
        );
    }

    #[test]
    fn the_line_behind_the_last_break_is_counted_as_the_numbers_beside_it_do() {
        let known = known(&[("a.rs", "one\ntwo\n")], &[]);
        let said = |line| told(judge(&printed(Some("a.rs"), line, None), None, "p", &known));
        assert!(said(3).starts_with("Location"));
        assert!(said(4).starts_with("No line 4. a.rs ends at line 3."));
        assert_eq!(
            told(judge_file("a.rs", None, "p", &known)),
            "Enter a line from 1 to 3, optionally followed by :column."
        );
    }

    #[test]
    fn the_end_of_a_path_is_enough_if_only_one_file_has_it() {
        let gone = [
            ("board.rs", "-"),
            ("nowhere.rs", "-"),
            ("src/board.rs", "x"),
        ];
        let some = known(
            &gone,
            &[
                ("board.rs", &["src/board.rs", "src/keyboard.rs"]),
                ("nowhere.rs", &[]),
            ],
        );
        let line = printed(Some("board.rs"), 1, None);
        assert_eq!(
            told(judge(&line, None, "p", &known(&gone, &[]))),
            "names board.rs"
        );
        assert_eq!(
            told(judge(&line, None, "p", &some)),
            "Location in the current copy | src/board.rs:1 x -> src/board.rs:1"
        );
        let many = known(&gone, &[("board.rs", &["src/board.rs", "old/Board.rs"])]);
        assert_eq!(
            told(judge(&line, None, "p", &many)),
            "More than one file has this name. Choose a path. \
             | src/board.rs  -> src/board.rs:1 | old/Board.rs  -> old/Board.rs:1"
        );
        let nowhere = printed(Some("nowhere.rs"), 1, None);
        assert_eq!(
            told(judge(&nowhere, None, "p", &some)),
            "No nowhere.rs in this copy. Check the path or branch."
        );
        let words = Printed {
            sure: false,
            ..nowhere
        };
        assert_eq!(told(judge(&words, None, "p", &some)), "words");
        let outside = printed(Some("/etc/hosts"), 1, None);
        assert_eq!(
            told(judge(&outside, None, "p", &some)),
            "Outside p. Only this folder is available."
        );
    }

    #[test]
    fn a_private_file_can_still_be_chosen() {
        let refusal = Refusal {
            status: Some(403),
            message: "This name looks private. Choose to open it explicitly.".into(),
        };
        let known = Known {
            files: vec![(".env".into(), Err(refusal))],
            names: Vec::new(),
        };
        assert_eq!(
            told(judge(&printed(Some(".env"), 3, None), None, "p", &known)),
            "This name looks private. Choose to open it explicitly. | .env  -> .env:3"
        );
    }
}
