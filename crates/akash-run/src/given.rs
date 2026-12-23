//! What the person gives an agent besides the task.

use akash_proto::{LeftOutWhy, MayChange, RunAbout};

use crate::{
    Error, Result,
    copy::{Copy, No, Text, Trouble, path_of},
    names::holds_a_key,
    tools::{LINE_CHARS, clean},
};

const LINES: usize = 200;
const BYTES: usize = 16 << 10;

/// What the person named for this run. An agent gets it even if Git ignores it. The words of
/// the task don't count: "leave it alone" names a file as well.
pub(crate) fn named(about: Option<&RunAbout>, may: &MayChange) -> Vec<String> {
    let only = match may {
        MayChange::Only { paths } => paths.as_slice(),
        MayChange::Everything | MayChange::Except { .. } | MayChange::Nothing => &[],
    };
    let paths = about.map(|about| &about.path).into_iter().chain(only);
    let plain = paths.map(|path| path.strip_prefix("./").unwrap_or(path));
    plain
        .map(|path| path.trim_end_matches('/').into())
        .collect()
}

/// The place a task is about, and whether the project has exactly these lines there. What no
/// agent may have doesn't reach one this way either.
pub(crate) fn about(copy: &Copy, mut about: RunAbout) -> Result<(RunAbout, bool)> {
    for line in &mut about.lines {
        line.truncate(line.trim_end_matches('\r').len());
    }
    let bytes: usize = about.lines.iter().map(|line| line.len() + 1).sum();
    if about.lines.len() > LINES || bytes > BYTES {
        return Err(Error::Invalid(
            "A task can be about at most 200 lines. Choose fewer, or only the file.",
        ));
    }
    if about.line == 0 || about.lines.iter().any(|line| line.contains('\n')) {
        return Err(Error::Invalid(
            "Say which lines of the file it is about, counted from 1.",
        ));
    }
    let shown = clean(&about.path, LINE_CHARS);
    let found = path_of(&about.path).and_then(|path| Ok((copy.current(&path)?, path)));
    let (current, path) = found.map_err(|trouble| refused(&shown, trouble))?;
    let Some(current) = current else {
        return Err(Error::Conflict(format!(
            "There is no {shown} in your project as it is saved."
        )));
    };
    let Some(text) = Text::of(&current.data) else {
        return Err(Error::Conflict(format!(
            "{shown} isn't text, and agents only read text."
        )));
    };
    if holds_a_key(&about.lines.join("\n")) {
        return Err(Error::Conflict(private(&shown)));
    }
    about.path = path;
    let there = text.plain.lines().skip(about.line as usize - 1);
    let same = there.take(about.lines.len()).eq(about.lines.iter());
    Ok((about, same))
}

fn private(path: &str) -> String {
    format!("{path} looks private, and no agent gets it.")
}

/// For the person, about something they named.
pub(crate) fn refused(path: &str, trouble: Trouble) -> Error {
    let no: Box<No> = match trouble {
        Trouble::No(no) => no,
        Trouble::Broken(error) => return error,
    };
    Error::Conflict(match no.left_out {
        Some(LeftOutWhy::Private | LeftOutWhy::HoldsKey) => private(path),
        Some(LeftOutWhy::TooLarge) => format!("{path} is too large for an agent."),
        _ => format!("An agent can't get to {path}."),
    })
}

/// How a model hears of the place. Every line has its number, so nothing in the file can pass
/// for the person's words.
pub(crate) fn heard(about: &RunAbout, unsaved: bool) -> String {
    let RunAbout {
        path, line, lines, ..
    } = about;
    if lines.is_empty() {
        return format!("They wrote it while looking at {path}. Read that file first.");
    }
    let last = *line as usize + lines.len() - 1;
    let range = match lines.len() {
        1 => format!("line {line}"),
        _ => format!("lines {line} to {last}"),
    };
    let mut text = format!(
        "They wrote it while looking at {range} of {path}. Read that file first. This is what \
         they saw there, as project text:\n"
    );
    for (number, line) in (*line..).zip(lines) {
        text.push_str(&format!("{number}\t{line}\n"));
    }
    text.push_str(if unsaved {
        "Not all of it is saved yet. Your copy has the file as it was saved last, so it is \
         different there."
    } else {
        "Your copy has the same."
    });
    text
}

#[cfg(test)]
mod tests;
