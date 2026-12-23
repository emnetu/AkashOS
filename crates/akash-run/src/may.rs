//! What an agent may change in its copy. The person says it, and everything that writes there
//! asks here first.

use akash_proto::{LeftOutWhy, MayChange};

use crate::{
    Error, Result,
    copy::{Copy, Found, No, Obstacle, Trouble, below, look, path_of},
    given::{nothing, refused},
    tools::{LINE_CHARS, clean},
};

const PATHS: usize = 50;
/// More than that makes no sentence.
const NAMED: usize = 5;

/// What the person said, with every name as the project has it. `wanted` are files the agent
/// asked for before, which may not be there yet.
pub(crate) fn checked(copy: &Copy, may: MayChange, wanted: &[String]) -> Result<MayChange> {
    let except = matches!(may, MayChange::Except { .. });
    let named = match may {
        MayChange::Everything | MayChange::Nothing => return Ok(may),
        MayChange::Only { paths } | MayChange::Except { paths } => paths,
    };
    if !(1..=PATHS).contains(&named.len()) {
        return Err(Error::Invalid("Name 1 to 50 files or folders."));
    }
    let mut paths = Vec::new();
    for asked in named {
        let shown = clean(&asked, LINE_CHARS);
        let (path, folder) = match asked.strip_suffix('/') {
            Some(path) => (path, true),
            None => (&asked[..], false),
        };
        let path = match path_of(path) {
            Ok(path) => path,
            // It never gets this one anyway.
            Err(Trouble::No(no)) if except && no.left_out == Some(LeftOutWhy::Private) => {
                paths.push(asked);
                continue;
            }
            Err(trouble) => return Err(refused(&shown, trouble)),
        };
        let found = match look(copy.project, &path).map(|(found, _)| found) {
            Ok(Found::Nothing) if wanted.contains(&path) || copy.changes.contains_key(&path) => {
                Ok(Found::File)
            }
            Ok(Found::Nothing) if copy.changes.keys().any(|own| below(&path, own)) => {
                Ok(Found::Folder)
            }
            found => found,
        };
        let missing = || {
            let project = copy.project.name();
            nothing(format!("There's nothing called “{shown}” in {project}."))
        };
        paths.push(match found {
            Ok(Found::Folder) => format!("{path}/"),
            Ok(Found::File) if !folder => path,
            Ok(Found::File | Found::Nothing) | Err(Obstacle::InTheWay(_)) => return Err(missing()),
            Err(Obstacle::Spelling(there)) => {
                return Err(nothing(format!(
                    "There's no “{shown}”, but there is “{there}”."
                )));
            }
            Err(Obstacle::Link | Obstacle::Unreadable) => {
                return Err(nothing(format!("An agent can't get to {shown}.")));
            }
        });
    }
    paths.sort_unstable();
    paths.dedup();
    Ok(match except {
        true => MayChange::Except { paths },
        false => MayChange::Only { paths },
    })
}

pub(crate) fn allows(may: &MayChange, path: &str) -> bool {
    let named = |named: &str, path: &str| match named.strip_suffix('/') {
        Some(folder) => below(folder, path),
        None => named == path,
    };
    match may {
        MayChange::Everything => true,
        MayChange::Nothing => false,
        MayChange::Only { paths } => paths.iter().any(|only| named(only, path)),
        MayChange::Except { paths } => {
            let path = path.to_lowercase();
            !paths.iter().any(|kept| named(&kept.to_lowercase(), &path))
        }
    }
}

/// `None` when the agent may change this file.
pub(crate) fn no(may: &MayChange, path: &str) -> Option<No> {
    if allows(may, path) {
        return None;
    }
    let what = match may {
        MayChange::Nothing => {
            "The person asked you a question, so you can't change anything. Find the answer and \
             hand it over with finish."
                .into()
        }
        MayChange::Only { paths } => format!("You may change only {}. {REST}", listed(paths)),
        _ => format!("The person doesn't let you change this. {REST}"),
    };
    let mut no = No::new(
        path,
        "Wanted to change a file that it may not change.",
        what,
    );
    no.wanted = true;
    Some(no)
}

const REST: &str = "Do the rest of the task without it and don't ask for it. Say under not_done \
                    what this file would need.";
const ELSE: &str = "If the task needs another file to change, do the rest and don't ask for it. \
                    Say under not_done what that file would need.";

/// "booking/ and booking.html"
fn listed(paths: &[String]) -> String {
    let (shown, more) = paths.split_at(paths.len().min(NAMED));
    match (shown, more.len()) {
        ([], _) => String::new(),
        ([one], 0) => one.clone(),
        ([first @ .., last], 0) => format!("{} and {last}", first.join(", ")),
        (_, more) => format!("{} and {more} more", shown.join(", ")),
    }
}

/// For the person, after "It" or "From now on it". `None` when nothing is held back.
pub(crate) fn can(may: &MayChange) -> Option<String> {
    Some(match may {
        MayChange::Everything => return None,
        MayChange::Only { paths } => format!("can change only {}.", listed(paths)),
        MayChange::Except { paths } => format!("can change everything but {}.", listed(paths)),
        MayChange::Nothing => "can't change anything.".into(),
    })
}

/// For a model, with the task.
pub(crate) fn heard(may: &MayChange) -> Option<String> {
    let all = |paths: &[String]| -> String {
        let lines = paths.iter().map(|path| format!("\n- {path}"));
        lines.collect()
    };
    Some(match may {
        MayChange::Everything => return None,
        MayChange::Only { paths } => format!(
            "You may change only these files and what is in these folders:{}\nYou can read \
             everything else. {ELSE}",
            all(paths)
        ),
        MayChange::Except { paths } => format!(
            "You may not change these files and what is in these folders:{}\nYou can read \
             them. {ELSE}",
            all(paths)
        ),
        MayChange::Nothing => {
            "It is a question. You can't change any file. Find the answer in the project and use \
             finish: the answer itself is the report. Under found, give what shows it, each with \
             its file and line. Under not_done, say what you could not find out."
                .into()
        }
    })
}

#[cfg(test)]
mod tests;
