//! What the words in the asking field look for: a file by its name, words in all files, or
//! the line that a compiler or a test printed.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Query {
    /// Nothing is asked yet.
    Nothing,
    Line(Printed),
    /// `src/board.rs:`, with the line still to come.
    LineOf(String),
    Words(Words),
    /// A text search in exactly this project, even if another one is open.
    InProject {
        project: String,
        words: Words,
    },
    /// Several words that don't say they are about files. "Why is it slow?" is a question,
    /// even if some file has that line.
    Several,
}

/// A line as tools print it. Lines and columns count from 1, columns in characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Printed {
    /// Without one it is the file someone is in.
    pub path: Option<String>,
    pub line: u32,
    pub column: Option<u32>,
    /// It can be nothing else. `localhost:8080` and `row(3)` could also be words, so they
    /// are only a line if there is such a file.
    pub sure: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub text: String,
    pub names: bool,
    pub lines: bool,
    /// Not as a part of longer words.
    pub whole: bool,
}

/// Whether somebody wrote down a place in a file and nothing around it. That is never a
/// question, not even if there is no such place.
pub fn is_place(asked: &str) -> bool {
    match read(asked) {
        Query::Line(line) => {
            line.sure && (line.path.is_none() || !meant(asked).contains(char::is_whitespace))
        }
        Query::LineOf(_) => true,
        _ => false,
    }
}

/// A name on its own might be a project or mail. Only explicit file
/// instructions should stop the asking field when there are no folders.
pub fn asks_for_files(asked: &str) -> bool {
    let asked = asked.trim();
    if kind(asked).0.is_some() || is_place(asked) {
        return true;
    }
    let target = meant(asked);
    let path = target
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(target);
    let opens_path = target != asked && (path.contains(['/', '\\']) || looks_like_path(path));
    opens_path
        || asked.eq_ignore_ascii_case("compare changes")
        || asked.eq_ignore_ascii_case("show diff")
        || after(asked, "compare changes in").is_some()
}

/// Without the words that only say to go there.
fn meant(asked: &str) -> &str {
    let asked = asked.trim();
    after(asked, "open")
        .or_else(|| after(asked, "go to"))
        .unwrap_or(asked)
}

pub fn read(asked: &str) -> Query {
    // The whole label belongs to the command list. Once someone has
    // chosen a search, the same words can be its literal contents.
    if super::is_search_label(asked) {
        return Query::Nothing;
    }
    search(asked)
}

pub fn search(asked: &str) -> Query {
    if let Some((identifier, project)) = defined_in(asked.trim()) {
        return Query::InProject {
            project: project.to_owned(),
            words: Words {
                text: identifier.to_owned(),
                names: false,
                lines: true,
                whole: false,
            },
        };
    }
    let asked = meant(asked);
    if asked.is_empty() {
        return Query::Nothing;
    }
    let (kind, rest) = kind(asked);
    let quoted = rest.len() > 2 && rest.starts_with('"') && rest.ends_with('"');
    if matches!(kind, None | Some("file")) && !quoted {
        if let Some(line) = printed(rest) {
            return Query::Line(line);
        }
        if let Some(path) = rest.strip_suffix(':').filter(|path| looks_like_path(path)) {
            return Query::LineOf(path.to_owned());
        }
    }
    if kind.is_none() && !quoted && rest.contains(char::is_whitespace) {
        return Query::Several;
    }
    let mut text = rest;
    if kind == Some("find") {
        text = before(text, "in all files")
            .or_else(|| before(text, "in files"))
            .unwrap_or(text);
    }
    if text.len() > 2 && text.starts_with('"') && text.ends_with('"') {
        text = &text[1..text.len() - 1];
    }
    Query::Words(Words {
        text: text.to_owned(),
        names: matches!(kind, None | Some("file")) && !quoted,
        lines: kind.map_or(quoted, |kind| kind != "file"),
        whole: kind == Some("word"),
    })
}

/// Only the complete instruction changes the meaning of `find`. A match is still
/// just a line containing the identifier. Quoted text and `find:` stay literal.
fn defined_in(asked: &str) -> Option<(&str, &str)> {
    let (find, rest) = asked.split_once(' ')?;
    if !find.eq_ignore_ascii_case("find") {
        return None;
    }
    let rest = after(rest.trim_start(), "where")?;
    let (name, rest) = rest.split_once(char::is_whitespace)?;
    let mut letters = name.chars();
    let first = letters.next()?;
    if !(first == '_' || first.is_alphabetic()) || !letters.all(|c| c == '_' || c.is_alphanumeric())
    {
        return None;
    }
    let rest = after(rest.trim_start(), "is")?;
    let rest = rest.trim_end_matches('?').trim_end();
    let project = if rest.eq_ignore_ascii_case("defined") || rest.eq_ignore_ascii_case("defined in")
    {
        ""
    } else {
        after(after(rest, "defined")?, "in")?
    };
    // The usual "find ... in files" explicitly asks for the preceding text.
    if project.eq_ignore_ascii_case("files") || project.eq_ignore_ascii_case("all files") {
        return None;
    }
    Some((name, project))
}

/// A colon or an opening quote explicitly asks for text, even if the
/// words inside would otherwise change a setting.
pub fn literal_text(asked: &str) -> bool {
    let asked = asked.trim_start();
    asked.get(..5).is_some_and(|head| {
        head.eq_ignore_ascii_case("text:") || head.eq_ignore_ascii_case("find:")
    }) || after(asked, "text").is_some_and(|rest| rest.starts_with('"'))
}

/// Leave unquoted text-size commands to Settings, including the setting
/// name on its own. A longer phrase such as "size of the boat" stays literal.
fn text_size(rest: &str) -> bool {
    let lower = rest.to_ascii_lowercase();
    let mut words = lower.split_whitespace();
    match (words.next(), words.next(), words.next()) {
        (Some("size" | "larger" | "bigger" | "smaller" | "tinier"), None, _) => true,
        (Some("size"), Some(value), None) => {
            let number = value
                .strip_suffix("px")
                .or_else(|| value.strip_suffix("pt"))
                .unwrap_or(value);
            !number.is_empty() && number.bytes().all(|c| c.is_ascii_digit())
        }
        _ => false,
    }
}

/// `find`, `file`, `text` or `word`, and what follows.
fn kind(asked: &str) -> (Option<&'static str>, &str) {
    for kind in ["file", "find", "text", "word"] {
        if asked.eq_ignore_ascii_case(kind) {
            return (Some(kind), "");
        }
        if let Some(rest) = after(asked, kind) {
            if kind == "text" && text_size(rest) {
                return (None, asked);
            }
            return (Some(kind), rest);
        }
        if let Some((head, rest)) = asked.split_once(':')
            && head.eq_ignore_ascii_case(kind)
        {
            return (Some(kind), rest.trim_start());
        }
    }
    (None, asked)
}

/// What comes after a word and a space.
fn after<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let head = text.get(..word.len())?;
    let rest = &text[word.len()..];
    (head.eq_ignore_ascii_case(word) && rest.starts_with(char::is_whitespace))
        .then(|| rest.trim_start())
}

/// What comes before a space and some words at the end.
fn before<'a>(text: &'a str, words: &str) -> Option<&'a str> {
    let cut = text.len().checked_sub(words.len())?;
    let tail = text.get(cut..)?;
    let rest = &text[..cut];
    (tail.eq_ignore_ascii_case(words) && rest.ends_with(char::is_whitespace))
        .then(|| rest.trim_end())
}

fn looks_like_path(text: &str) -> bool {
    !text.is_empty()
        && (text.contains(['.', '/', '\\']))
        && !text.contains(|c: char| c.is_whitespace() || "\"'`<>|*?;,".contains(c))
}

/// Finds a line of a file anywhere in pasted text.
pub fn printed(text: &str) -> Option<Printed> {
    if let Some(rest) = text.strip_prefix(':').or_else(|| after(text, "line"))
        && let Some((line, column, "")) = numbers(rest)
    {
        return Some(Printed {
            path: None,
            line,
            column,
            sure: true,
        });
    }
    if let Some(found) = python(text) {
        return Some(found);
    }
    let opens = |c: char| c.is_whitespace() || "(\"'`>[=".contains(c);
    let starts = std::iter::once(0).chain(
        text.char_indices()
            .filter(|(_, c)| opens(*c))
            .map(|(at, c)| at + c.len_utf8()),
    );
    starts.into_iter().find_map(|at| from(&text[at..]))
}

/// `src/board.rs:8:21` or `src/board.ts(8,21)` at the start of the text.
fn from(text: &str) -> Option<Printed> {
    let drive = match text.as_bytes() {
        [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic() => 2,
        _ => 0,
    };
    let belongs = |c: char| c.is_alphanumeric() || "_./\\-@+~$%#[]".contains(c);
    let end = text[drive..]
        .find(|c| !belongs(c))
        .map(|at| at + drive)
        .filter(|at| *at > drive)?;
    let path = &text[..end];
    // `10:30` is a time, and a bracket that doesn't close stands around the path.
    if path.bytes().all(|b| b.is_ascii_digit())
        || (path.starts_with('[') && !path.contains(']'))
        || path.ends_with(['.', '/', '\\'])
    {
        return None;
    }
    let rest = &text[end..];
    let (line, column, rest) = if let Some(rest) = rest.strip_prefix(':') {
        numbers(rest)?
    } else {
        let (inside, rest) = rest.strip_prefix('(')?.split_once(')')?;
        let (line, column) = match inside.split_once(',') {
            Some((line, column)) => (number(line)?, Some(number(column.trim_start())?)),
            None => (number(inside)?, None),
        };
        (line, column, rest)
    };
    let ends = rest.chars().next().is_none_or(|c| {
        c.is_whitespace()
            || "):,;]'\"`".contains(c)
            || (c == '.' && rest[1..].chars().next().is_none_or(char::is_whitespace))
    });
    ends.then(|| Printed {
        path: Some(path.replace('\\', "/")),
        line,
        column,
        sure: text[end..].starts_with(':') && path.contains(['.', '/', '\\']),
    })
}

/// `File "src/board.py", line 8`.
fn python(text: &str) -> Option<Printed> {
    let (_, rest) = text.split_once("File \"")?;
    let (path, rest) = rest.split_once("\", line ")?;
    let digits = rest.find(|c: char| !c.is_ascii_digit());
    Some(Printed {
        path: Some(path.replace('\\', "/")),
        line: number(&rest[..digits.unwrap_or(rest.len())])?,
        column: None,
        sure: true,
    })
}

/// `8` or `8:21`, and what follows.
fn numbers(text: &str) -> Option<(u32, Option<u32>, &str)> {
    let digits = |text: &str| {
        text.find(|c: char| !c.is_ascii_digit())
            .unwrap_or(text.len())
    };
    let (line, rest) = text.split_at(digits(text));
    let line = number(line)?;
    if let Some(more) = rest.strip_prefix(':') {
        let (column, after) = more.split_at(digits(more));
        if let Some(column) = number(column) {
            return Some((line, Some(column), after));
        }
    }
    Some((line, None, rest))
}

fn number(text: &str) -> Option<u32> {
    let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| text.parse().unwrap_or(u32::MAX))
}

/// The paths that a printed one can stand for, the likeliest first. Tools print them from
/// the folder they ran in, or from the root of the disk. Nothing if it lies outside.
pub fn inside(path: &str, project: &str) -> Vec<String> {
    let absolute = path.starts_with('/') || path.as_bytes().get(1) == Some(&b':');
    let own = format!("{}/", project.to_lowercase());
    // Lowercase can have another length, and then only the exact name counts.
    let lower = path.to_lowercase();
    let lower = if lower.len() == path.len() {
        lower
    } else {
        path.to_owned()
    };
    let below = |from: &str| lower.find(from).map(|at| &path[at + from.len()..]);
    let mut found = Vec::new();
    if absolute {
        found.extend(below(&format!("/{own}")));
    } else {
        found.push(path);
        found.extend(lower.starts_with(&own).then(|| &path[own.len()..]));
    }
    let mut found: Vec<String> = found.into_iter().filter_map(tidy).collect();
    found.dedup();
    found
}

/// Without `.` and `..`. Nothing if it leads out.
fn tidy(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_instructions_are_distinct_from_ordinary_questions() {
        for asked in [
            "file harbour",
            "find quay",
            "find: parcel",
            "word title",
            "text hello",
            "Find where shore_light is defined in foldmouth",
            "line 4",
            "board.rs:9",
            "open \"src/shore light.rs\"",
            "Compare changes in card.rs",
            "Show diff",
        ] {
            assert!(asks_for_files(asked), "{asked}");
        }
        for asked in [
            "",
            "Foldmouth",
            "quay",
            "What needs me?",
            "open my notes",
            "Show pull requests",
            "What is Sorrel doing?",
        ] {
            assert!(!asks_for_files(asked), "{asked}");
        }
    }

    fn words(text: &str, names: bool, lines: bool, whole: bool) -> Query {
        Query::Words(Words {
            text: text.into(),
            names,
            lines,
            whole,
        })
    }

    #[test]
    fn a_search_label_leaves_enter_to_its_command() {
        for asked in [
            "Find a file",
            "Find in files",
            "  FIND A FILE ",
            "find in files",
        ] {
            assert!(
                asks_for_files(asked),
                "{asked} still needs files in the sample day"
            );
            assert_eq!(read(asked), Query::Nothing, "{asked}");
        }
    }

    #[test]
    fn explicit_searches_can_still_look_for_the_words_of_a_command() {
        for text in ["a file", "in files"] {
            for asked in [
                format!("find: {text}"),
                format!("find \"{text}\""),
                format!("text: {text}"),
                format!("text {text}"),
            ] {
                assert_eq!(read(&asked), words(text, false, true, false), "{asked}");
            }
            assert!(literal_text(&format!("find: {text}")));
        }
        for text in ["a file name", "a file.", "in files now"] {
            assert_eq!(
                read(&format!("find {text}")),
                words(text, false, true, false)
            );
        }
    }

    #[test]
    fn changing_text_size_is_not_a_file_search() {
        for asked in [
            "text size",
            "text size 22",
            "Text  SIZE  21",
            "text size 16px",
            "text bigger",
        ] {
            assert!(!asks_for_files(asked), "{asked}");
            assert_eq!(read(asked), Query::Several, "{asked}");
        }
    }

    #[test]
    fn text_size_can_still_be_sought_literally() {
        for asked in ["text: size 22", "TEXT:size 22", "text \"size 22\""] {
            assert!(literal_text(asked), "{asked}");
            assert!(asks_for_files(asked), "{asked}");
            assert_eq!(read(asked), words("size 22", false, true, false));
        }
        for asked in [
            "text: literal",
            "text size of the boat",
            "text size 22 in notes",
            "file text size 22",
            "find text size 22",
            "Find where size is defined in Paper Boats",
        ] {
            assert!(asks_for_files(asked), "{asked}");
        }
    }

    fn line(path: &str, line: u32, column: Option<u32>) -> Option<Printed> {
        Some(Printed {
            path: Some(path.into()),
            line,
            column,
            sure: true,
        })
    }

    #[test]
    fn a_word_is_a_name_unless_someone_says_where_to_look() {
        assert_eq!(read("  "), Query::Nothing);
        assert_eq!(read("boa"), words("boa", true, false, false));
        assert_eq!(read("open boa"), words("boa", true, false, false));
        assert_eq!(read("file boa"), words("boa", true, false, false));
        assert_eq!(read("file "), words("", true, false, false));
        assert_eq!(read("find"), words("", false, true, false));
        assert_eq!(
            read("Find late in all files"),
            words("late", false, true, false)
        );
        assert_eq!(
            read("find: late in files"),
            words("late", false, true, false)
        );
        assert_eq!(read("word at"), words("at", false, true, true));
        assert_eq!(
            read("\"open the door\""),
            words("open the door", false, true, false)
        );
        assert_eq!(
            read("find \"in files\""),
            words("in files", false, true, false)
        );
        assert_eq!(read("finder"), words("finder", true, false, false));
        assert_eq!(read("übersicht"), words("übersicht", true, false, false));
    }

    #[test]
    fn only_a_single_identifier_and_the_full_project_name_are_sought() {
        for (asked, identifier, project) in [
            (
                "Find where shore_light is defined in foldmouth",
                "shore_light",
                "foldmouth",
            ),
            (
                "  FIND where HarborBell2 IS defined IN Paper Boats?  ",
                "HarborBell2",
                "Paper Boats",
            ),
            (
                "find where _lamp is defined in Pier in east",
                "_lamp",
                "Pier in east",
            ),
            ("find where bell is defined in", "bell", ""),
            ("find where bell is defined", "bell", ""),
        ] {
            let Query::InProject {
                project: scope,
                words,
            } = read(asked)
            else {
                panic!("Expected a named search for {asked}");
            };
            assert_eq!((words.text.as_str(), scope.as_str()), (identifier, project));
            assert!(words.lines && !words.names && !words.whole);
        }
    }

    #[test]
    fn literal_searches_keep_the_whole_phrase() {
        let phrase = "where shore_light is defined in foldmouth";
        let literal = words(phrase, false, true, false);
        assert_eq!(read(&format!("find \"{phrase}\"")), literal);
        assert_eq!(read(&format!("find: {phrase}")), literal);
        assert_eq!(read(&format!("text {phrase}")), literal);
        assert_eq!(
            read(&format!("file {phrase}")),
            words(phrase, true, false, false)
        );
        assert_eq!(
            read("find where light is defined in all files"),
            words("where light is defined", false, true, false)
        );
        for text in [
            "shore_light in foldmouth",
            "where \"shore_light\" is defined in foldmouth",
            "where shore light is defined in foldmouth",
            "where 3lamps is defined in foldmouth",
            "where lamps.rs is defined in foldmouth",
            "where shore_light is used in foldmouth",
        ] {
            assert_eq!(
                read(&format!("find {text}")),
                words(text, false, true, false)
            );
        }
    }

    #[test]
    fn whole_sentences_are_not_looked_for_in_files() {
        for text in [
            "Why is my computer slow?",
            "Open a terminal",
            "open the note Packing for Tokyo",
            "bigger text",
        ] {
            assert_eq!(read(text), Query::Several, "{text}");
        }
    }

    #[test]
    fn a_line_is_found_in_whatever_a_tool_printed() {
        for (text, expected) in [
            ("src/board.rs:8:21", line("src/board.rs", 8, Some(21))),
            ("src/board.rs:8", line("src/board.rs", 8, None)),
            ("  --> src/board.rs:8:21", line("src/board.rs", 8, Some(21))),
            (
                "at draw (web/board.js:4:12)",
                line("web/board.js", 4, Some(12)),
            ),
            ("[src/board.rs:8]", line("src/board.rs", 8, None)),
            ("See ./src/board.rs:8.", line("./src/board.rs", 8, None)),
            (
                "app/[id]/page.tsx:3:5",
                line("app/[id]/page.tsx", 3, Some(5)),
            ),
            (
                r"C:\dev\crossing\src\board.rs:8:21: error",
                line("C:/dev/crossing/src/board.rs", 8, Some(21)),
            ),
            (
                "File \"src/board.py\", line 8, in draw",
                line("src/board.py", 8, None),
            ),
        ] {
            assert_eq!(printed(text), expected, "{text}");
        }
        let here = printed("line 8:21").unwrap();
        assert_eq!((here.path, here.line, here.column), (None, 8, Some(21)));
        assert_eq!(printed(":12").unwrap().line, 12);
    }

    #[test]
    fn what_only_resembles_a_line_stays_words() {
        for text in ["std::fmt", "at 10:30", "row: 3", "line them up", "a.b:c"] {
            assert_eq!(printed(text), None, "{text}");
        }
        for text in ["localhost:8080", "src/board.ts(8,21)", "row(3)"] {
            assert!(!printed(text).unwrap().sure, "{text}");
        }
        assert_eq!(
            read("find board.rs:8"),
            words("board.rs:8", false, true, false)
        );
        assert_eq!(read("src/board.rs:"), Query::LineOf("src/board.rs".into()));
        assert_eq!(read("error:"), words("error:", true, false, false));
    }

    #[test]
    fn a_place_alone_is_never_a_question() {
        for text in [
            "src/gone.rs:22",
            "go to a.rs:8:21",
            "a.rs:",
            "line 8",
            ":8:21",
        ] {
            assert!(is_place(text), "{text}");
        }
        for text in ["why does a.rs:8 fail", "localhost:8080", "a.rs", "error:"] {
            assert!(!is_place(text), "{text}");
        }
    }

    #[test]
    fn a_printed_path_leads_into_the_project_or_nowhere() {
        assert_eq!(inside("./src/board.rs", "Crossing"), ["src/board.rs"]);
        assert_eq!(
            inside("C:/dev/crossing/src/board.rs", "Crossing"),
            ["src/board.rs"]
        );
        assert_eq!(
            inside("/work/crossing/src/../data/x", "Crossing"),
            ["data/x"]
        );
        assert_eq!(
            inside("crossing/src/board.rs", "Crossing"),
            ["crossing/src/board.rs", "src/board.rs"]
        );
        assert!(inside("/etc/hosts", "Crossing").is_empty());
        assert!(inside("../other/x.rs", "Crossing").is_empty());
    }
}
