//! What an agent can do. Nothing else reaches the copy, whoever the agent is.
//!
//! No tool runs a command. When commands come, a worker without a network runs them on a
//! copy of its own, and what it changed comes back as the same [`Effect`].

use std::{ops::ControlFlow, sync::atomic::AtomicBool};

use akash_proto::{LeftOut, RunPlace, RunStepKind, Said};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use crate::{
    copy::{Changed, Copy, FILE_BYTES, No, Text, Tried, below, folder_of, path_of},
    found::{FoundAnswer, found},
    handover::{Finish, Finished, Listed, finish},
    ignored::Unknown,
    question::{AskPerson, Asked, ask},
    store::{Mark, Record, Side, Write, digest_of_text},
    unseen::readable,
    walk::{Seen, walk},
};

const PAGE_LINES: usize = 2000;
const PAGE_BYTES: usize = 100 << 10;
const LISTED: usize = 1000;
const FOUND: usize = 100;
/// A longer line is cut, in search results and in the lines a question shows.
pub(crate) const LINE_CHARS: usize = 300;
/// Read by one search. Enough for a large project, and an end for an endless one.
const SEARCHED_BYTES: usize = 256 << 20;

pub(crate) const SAID: usize = 8000;
/// Files that a run remembers it would have changed.
const WANTED: usize = 50;

/// A tool as a provider is told about it.
#[derive(Debug, Clone)]
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    /// JSON Schema of its input. Every field counts as required, because some providers
    /// insist on that. A call that leaves one out is still understood where it can be.
    pub input: Value,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListFiles {
    /// A folder in the project, for example "src". Empty means the top folder.
    #[serde(default)]
    folder: String,
    /// true lists the files in all folders below it too.
    #[serde(default)]
    below: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Search {
    /// The exact text to find. It is not a pattern.
    text: String,
    /// Search only in this folder. Empty means the whole project.
    #[serde(default)]
    folder: String,
    /// true finds upper and lower case alike.
    #[serde(default)]
    ignore_case: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadFile {
    /// For example "src/main.rs".
    path: String,
    /// The first line to read, counted from 1.
    #[serde(default)]
    from_line: usize,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WriteFile {
    /// For example "src/main.rs". Folders that aren't there yet are created.
    path: String,
    /// The whole new text of the file, without line numbers.
    text: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EditFile {
    path: String,
    /// The text to replace, exactly as it is in the file, without line numbers. It must be
    /// in the file only once.
    old: String,
    /// What takes its place. Empty removes it.
    new: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeleteFile {
    path: String,
}

enum Call {
    List(ListFiles),
    Search(Search),
    Read(ReadFile),
    Write(WriteFile),
    Edit(EditFile),
    Delete(DeleteFile),
    Ask(AskPerson),
    Found(FoundAnswer),
    Finish(Finish),
}

/// Every tool there is, in the order an agent usually needs them.
pub fn tools() -> Vec<Tool> {
    fn tool<T: JsonSchema>(name: &'static str, description: &'static str) -> Tool {
        let settings = schemars::generate::SchemaSettings::draft07().with(|settings| {
            settings.inline_subschemas = true;
            settings.meta_schema = None;
        });
        let schema = settings.into_generator().into_root_schema_for::<T>();
        let mut input = schema.to_value();
        plain_schema(&mut input);
        Tool {
            name,
            description,
            input,
        }
    }
    vec![
        tool::<ListFiles>(
            "list_files",
            "Lists the files and folders in a folder of the project. A folder ends with a \
             slash. What Git ignores is left out.",
        ),
        tool::<Search>(
            "search",
            "Finds text in the files of the project and shows the lines that contain it.",
        ),
        tool::<ReadFile>(
            "read_file",
            "Reads a text file. Every line starts with its number and a tab, which are not \
             part of the file. A long file comes in parts.",
        ),
        tool::<WriteFile>(
            "write_file",
            "Adds a new file, or replaces the whole text of an existing one that you have \
             read to the end. To change a part of a file, use edit_file.",
        ),
        tool::<EditFile>("edit_file", "Replaces one piece of text in a file."),
        tool::<DeleteFile>(
            "delete_file",
            "Deletes a file that you have read to the end.",
        ),
        tool::<AskPerson>(
            "ask_person",
            "Asks the person something you can't find out yourself, and waits for the \
             answer. Ask only when the answer changes what you do.",
        ),
        tool::<FoundAnswer>(
            "found_answer",
            "Says that the project answers your question by now. Only for a question you were \
             told to look at again.",
        ),
        tool::<Finish>(
            "finish",
            "Hands your work to the person, who reviews it before anything in the project \
             changes. The first time you get all places you changed, with their numbers. Use \
             it again to say what each of them is for. That ends your work.",
        ),
    ]
}

/// Leaves only what every provider understands.
fn plain_schema(schema: &mut Value) {
    let Value::Object(fields) = schema else {
        return;
    };
    for unneeded in ["title", "default", "format", "minimum"] {
        fields.remove(unneeded);
    }
    if let Some(Value::Object(properties)) = fields.get_mut("properties") {
        properties.values_mut().for_each(plain_schema);
        let names = properties.keys().cloned().map(Value::String).collect();
        fields.insert("required".into(), Value::Array(names));
    }
    if let Some(items) = fields.get_mut("items") {
        plain_schema(items);
    }
}

fn parse(name: &str, input: &Value) -> Result<Call, No> {
    fn read<'a, T: Deserialize<'a>>(input: &'a Value) -> Result<T, No> {
        T::deserialize(input).map_err(|error| No {
            tell: format!("This tool can't be used like that: {error}."),
            step: "Used a tool in a way that doesn't work.".into(),
            ..No::default()
        })
    }
    Ok(match name {
        "list_files" => Call::List(read(input)?),
        "search" => Call::Search(read(input)?),
        "read_file" => Call::Read(read(input)?),
        "write_file" => Call::Write(read(input)?),
        "edit_file" => Call::Edit(read(input)?),
        "delete_file" => Call::Delete(read(input)?),
        "ask_person" => Call::Ask(read(input)?),
        "found_answer" => Call::Found(read(input)?),
        "finish" => Call::Finish(read(input)?),
        _ => {
            let names: Vec<&str> = tools().iter().map(|tool| tool.name).collect();
            return Err(No {
                tell: format!("There is no such tool. There are: {}.", names.join(", ")),
                step: "Asked for a tool that doesn't exist.".into(),
                said: Some(name.into()),
                ..No::default()
            });
        }
    })
}

pub(crate) enum Then {
    GoOn,
    Refused,
    Ask(Box<Asked>),
    /// The answer to its question, and the line that says so.
    Found(Said, RunPlace),
    Listed(Listed),
    Finish(Box<Finished>),
}

/// What a call did. Nothing of it is there until it is stored.
pub(crate) struct Effect {
    pub kind: RunStepKind,
    pub step: String,
    pub path: Option<String>,
    pub said: Option<Said>,
    /// What the agent gets back.
    pub tell: String,
    pub marks: Vec<(String, Mark)>,
    pub changed: Option<Changed>,
    pub left_out: Option<LeftOut>,
    /// It may not change the file in `path`.
    pub wanted: bool,
    pub then: Then,
}

impl Effect {
    pub fn new(kind: RunStepKind, step: impl Into<String>, tell: impl Into<String>) -> Self {
        Self {
            kind,
            step: step.into(),
            path: None,
            said: None,
            tell: tell.into(),
            marks: Vec::new(),
            changed: None,
            left_out: None,
            wanted: false,
            then: Then::GoOn,
        }
    }

    pub fn at(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into()).filter(|path| !path.is_empty());
        self
    }

    /// Everything about it that isn't a step.
    pub fn store(&self, write: &Write, record: &mut Record) -> crate::Result<()> {
        for (path, mark) in &self.marks {
            if write.mark(&record.run_id, path, mark)? {
                record.read += 1;
            }
        }
        if let Some(changed) = &self.changed {
            write.change(&record.run_id, changed)?;
            record.changed = changed.count as u32;
            record.listed = None;
        }
        if let Some(left) = &self.left_out
            && write.left_out(&record.run_id, left)?
        {
            record.left_out += 1;
        }
        if let Some(path) = self.path.as_ref().filter(|_| self.wanted)
            && record.wanted.len() < WANTED
            && !record.wanted.contains(path)
        {
            record.wanted.push(path.clone());
        }
        Ok(())
    }
}

impl From<No> for Effect {
    fn from(no: No) -> Self {
        let mut effect = Self::new(RunStepKind::Refused, no.step, no.tell);
        effect.left_out = no.left_out.and_then(|why| {
            let path = no.path.clone()?;
            Some(LeftOut { path, why })
        });
        effect.path = no.path;
        effect.wanted = no.wanted;
        effect.said = no.said.map(|text| said(&text, LINE_CHARS));
        effect.then = Then::Refused;
        effect
    }
}

/// An agent's words without characters that could change how the page around them reads.
pub(crate) fn said(text: &str, limit: usize) -> Said {
    Said(clean(text.trim(), limit))
}

pub(crate) fn clean(text: &str, limit: usize) -> String {
    let mut chars = text.chars().filter(|c| *c == '\n' || readable(*c));
    let mut clean: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        clean.push('…');
    }
    clean
}

/// Works out what one call does. The copy only changes when the effect is stored.
pub(crate) fn call(
    copy: &Copy,
    name: &str,
    input: &Value,
    record: &Record,
    now_ms: i64,
    stop: &AtomicBool,
) -> Tried<Effect> {
    match parse(name, input)? {
        Call::List(input) => list(copy, input, stop),
        Call::Search(input) => search(copy, input, now_ms, stop),
        Call::Read(input) => read(copy, input, now_ms),
        Call::Write(input) => write(copy, &path_of(&input.path)?, &input.text),
        Call::Edit(input) => edit(copy, &path_of(&input.path)?, &input.old, &input.new),
        Call::Delete(input) => {
            let path = path_of(&input.path)?;
            let mark = copy.store.mark(copy.run, &path)?;
            let changed = copy.delete(&path, &mark)?;
            let mut effect = change(
                changed,
                mark,
                false,
                "Deleted this file.".into(),
                "Deleted.",
            );
            effect.kind = RunStepKind::Deleted;
            Ok(effect)
        }
        Call::Ask(input) => ask(copy, input),
        Call::Found(input) => found(copy, input, record),
        Call::Finish(input) => finish(copy, input, record.listed.is_some()),
    }
}

pub(crate) fn write(copy: &Copy, path: &str, text: &str) -> Tried<Effect> {
    let mark = copy.store.mark(copy.run, path)?;
    let new = copy.current(path)?.is_none();
    let changed = copy.write(path, text, &mark)?;
    let lines = text.lines().count();
    let step = match (&changed.change, new) {
        (None, _) => "Put this file back as it was.".into(),
        (_, true) => format!("Added this file with {}.", lines_of(lines)),
        (_, false) => format!("Rewrote this file. It has {} now.", lines_of(lines)),
    };
    let ends = changed.now.as_deref().unwrap_or_default().ends_with(b"\n");
    let tell = match (ends, text.ends_with('\n')) {
        (true, false) => {
            "Written. The last line still has its line break. Only edit_file can take it away."
        }
        (false, true) => {
            "Written. The last line still has no line break. Only edit_file can add one."
        }
        _ => "Written.",
    };
    Ok(change(changed, mark, true, step, tell))
}

pub(crate) fn edit(copy: &Copy, path: &str, old: &str, new: &str) -> Tried<Effect> {
    let mark = copy.store.mark(copy.run, path)?;
    let before = copy.current(path)?;
    let known = before
        .as_ref()
        .is_some_and(|b| mark.knows == Some(digest_of_text(&b.data)));
    let behind = mark.knows.is_some() && !known && before.is_some_and(|b| b.in_project);
    let changed = copy.edit(path, old, new)?;
    let (old, new) = (old.lines().count(), new.lines().count());
    let step = match (&changed.change, new) {
        (None, _) => "Put this file back as it was.".into(),
        (_, 0) => format!("Removed {} from this file.", lines_of(old)),
        _ if old == new => format!("Changed {} in this file.", lines_of(old)),
        _ => format!("Replaced {} with {} in this file.", lines_of(old), new),
    };
    let tell = if behind {
        "Changed. The person has changed other parts of this file since you read it, so read \
         it again."
    } else {
        "Changed."
    };
    Ok(change(changed, mark, known, step, tell))
}

pub(crate) fn lines_of(count: usize) -> String {
    match count {
        1 => "1 line".into(),
        _ => format!("{count} lines"),
    }
}

/// `known` says whether the agent knows every line of the file after this.
fn change(changed: Changed, mut mark: Mark, known: bool, step: String, tell: &str) -> Effect {
    let path = changed.path.clone();
    if known {
        mark.knows = changed.now.as_deref().map(digest_of_text);
    }
    let mut effect = Effect::new(RunStepKind::Changed, step, tell).at(&path);
    effect.marks = vec![(path, mark)];
    effect.changed = Some(changed);
    effect
}

fn list(copy: &Copy, input: ListFiles, stop: &AtomicBool) -> Tried<Effect> {
    let folder = folder_of(&input.folder)?;
    let (mut names, mut left_out, mut whole) = (Vec::new(), 0, true);
    if input.below {
        copy.folder(&folder)?;
        let to_the_end = walk(copy.project, &copy.named, &folder, stop, &mut |seen| {
            match seen {
                Seen::File(path) if !copy.changes.contains_key(path) => names.push(path.into()),
                Seen::File(_) => {}
                Seen::LeftOut(..) => left_out += 1,
            }
            ControlFlow::Continue(())
        });
        whole = to_the_end.map_err(|Unknown| No::unknown(&folder))?;
        let own = copy.changes.iter();
        names.extend(
            own.filter(|(path, change)| change.agent != Side::Missing && below(&folder, path))
                .map(|(path, _)| path.clone()),
        );
        names.sort();
    } else {
        let (found, hidden) = copy.list(&folder)?;
        left_out = hidden;
        for (name, directory) in found {
            names.push(if directory { format!("{name}/") } else { name });
        }
    }
    let count = names.len();
    names.truncate(LISTED);
    let mut tell = names.join("\n");
    if count == 0 {
        tell.push_str("There is nothing in it.");
    }
    if count > LISTED {
        tell.push_str(&format!(
            "\n\n{} more are not shown. List a folder further down to see them.",
            count - LISTED
        ));
    }
    if !whole {
        tell.push_str("\n\nThe project is too large to list as a whole. More files are missing.");
    }
    if left_out > 0 {
        tell.push_str(&format!(
            "\n\n{left_out} left out: private files, links, Git's own data and what Git ignores."
        ));
    }
    let what = match (folder.is_empty(), input.below) {
        (true, false) => "Looked at the top folder of the project.",
        (true, true) => "Looked at the names of all files.",
        (false, false) => "Looked at what is in this folder.",
        (false, true) => "Looked at the names of all files below this folder.",
    };
    Ok(Effect::new(RunStepKind::Looked, what, tell).at(folder))
}

fn search(copy: &Copy, input: Search, now_ms: i64, stop: &AtomicBool) -> Tried<Effect> {
    if input.text.trim().is_empty() || input.text.contains('\n') {
        return Err(No {
            tell: "Search for some text within one line.".into(),
            step: "Searched for nothing in particular.".into(),
            ..No::default()
        }
        .into());
    }
    let folder = folder_of(&input.folder)?;
    copy.folder(&folder)?;
    let mut hunt = Hunt {
        wanted: if input.ignore_case {
            input.text.to_lowercase()
        } else {
            input.text.clone()
        },
        ignore_case: input.ignore_case,
        lines: Vec::new(),
        files: Vec::new(),
        bytes: 0,
    };
    // The agent's own versions first, because they are the ones that count.
    for (path, change) in &copy.changes {
        if change.agent != Side::Missing && below(&folder, path) {
            let data = copy.store.text(copy.run, path, false)?;
            hunt.look_into(path, &data);
        }
    }
    let mut reader = copy.project.reader();
    let to_the_end = walk(copy.project, &copy.named, &folder, stop, &mut |seen| {
        let Seen::File(path) = seen else {
            return ControlFlow::Continue(());
        };
        if copy.changes.contains_key(path) {
            return ControlFlow::Continue(());
        }
        // Too large, gone or a link: there is nothing to show from it.
        if let Ok((data, _)) = reader.read_tracked(path, FILE_BYTES) {
            hunt.look_into(path, &data);
        }
        if hunt.lines.len() >= FOUND || hunt.bytes >= SEARCHED_BYTES {
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    });
    let whole = to_the_end.map_err(|Unknown| No::unknown(&folder))? && hunt.lines.len() < FOUND;
    let mut tell = hunt.lines.join("\n");
    if hunt.lines.is_empty() {
        tell.push_str("Nothing found.");
    }
    if !whole {
        tell.push_str(
            "\n\nNot everything was searched. Search in a folder, or for something more exact.",
        );
    }
    let step = match hunt.lines.len() {
        0 => "Searched and found nothing.".into(),
        found => format!(
            "Searched and found {} in {}.",
            if whole {
                lines_of(found)
            } else {
                format!("at least {}", lines_of(found))
            },
            match hunt.files.len() {
                1 => "1 file".into(),
                files => format!("{files} files"),
            }
        ),
    };
    let mut effect = Effect::new(RunStepKind::Looked, step, tell).at(folder);
    effect.said = Some(said(&input.text, LINE_CHARS));
    for path in hunt
        .files
        .into_iter()
        .filter(|path| copy.is_from_project(path))
    {
        let mut mark = copy.store.mark(copy.run, &path)?;
        mark.at_ms = now_ms;
        mark.found = true;
        effect.marks.push((path, mark));
    }
    Ok(effect)
}

struct Hunt {
    wanted: String,
    ignore_case: bool,
    lines: Vec<String>,
    files: Vec<String>,
    bytes: usize,
}

impl Hunt {
    fn look_into(&mut self, path: &str, data: &[u8]) {
        self.bytes += data.len();
        let Some(text) = Text::of(data) else {
            return;
        };
        if self.lines.len() >= FOUND || crate::names::holds_a_key(&text.plain) {
            return;
        }
        let before = self.lines.len();
        for (i, line) in text.plain.lines().enumerate() {
            let at = if self.ignore_case {
                // Only finds the line: lower case can have another length.
                line.to_lowercase().contains(&self.wanted).then_some(0)
            } else {
                line.find(&self.wanted)
            };
            if let Some(at) = at {
                self.lines
                    .push(format!("{path}:{}: {}", i + 1, around(line, at)));
                if self.lines.len() >= FOUND {
                    break;
                }
            }
        }
        if self.lines.len() > before {
            self.files.push(path.into());
        }
    }
}

/// The part of a long line where something was found.
pub(crate) fn around(line: &str, at: usize) -> String {
    let first = line[..at].chars().count().saturating_sub(LINE_CHARS / 3);
    let mut chars = line.chars().skip(first);
    let mut part: String = chars.by_ref().take(LINE_CHARS).collect();
    if first > 0 {
        part.insert(0, '…');
    }
    if chars.next().is_some() {
        part.push('…');
    }
    part
}

fn read(copy: &Copy, input: ReadFile, now_ms: i64) -> Tried<Effect> {
    let path = path_of(&input.path)?;
    let (current, text) = copy.text(&path)?;
    let lines: Vec<&str> = text.plain.split_inclusive('\n').collect();
    let from = input.from_line.max(1);
    if from > lines.len().max(1) {
        return Err(No::new(
            &path,
            "Asked for lines that this file doesn't have.",
            format!("This file has {}.", lines_of(lines.len())),
        )
        .into());
    }
    let mut part = String::new();
    let mut to = from - 1;
    for line in lines.iter().skip(to).take(PAGE_LINES) {
        if part.len() + line.len() > PAGE_BYTES {
            break;
        }
        part.push_str(&format!("{}\t{line}", to + 1));
        to += 1;
    }
    let too_long = to + 1 == from && !lines.is_empty();
    if too_long {
        let end = lines[to].floor_char_boundary(PAGE_BYTES);
        part = format!("{from}\t{}", &lines[to][..end]);
        to = from;
    }
    let mut tell = match lines.len() {
        0 => format!("{path} is empty."),
        all => format!("{path}, lines {from} to {to} of {all}:\n{part}"),
    };
    if too_long {
        tell.push_str("\n\nThis line is too long and was cut. Change it with edit_file only.");
    } else if !lines.is_empty() && !part.ends_with('\n') {
        tell.push_str("\n\nThe last line has no line break.");
    }
    if to < lines.len() {
        tell.push_str(&format!("\n\nThe file goes on. Read from line {}.", to + 1));
    }

    let mut mark = copy.store.mark(copy.run, &path)?;
    let digest = digest_of_text(&current.data);
    let so_far = match &mark.so_far {
        Some((of, lines)) if *of == digest => *lines as usize,
        _ => 0,
    };
    let so_far = if from <= so_far + 1 && !too_long {
        so_far.max(to)
    } else {
        so_far
    };
    let step = match (from, to >= lines.len()) {
        (1, true) => "Read this file.".into(),
        _ => format!("Read lines {from} to {to} of this file."),
    };
    if so_far >= lines.len() {
        mark.knows = Some(digest.clone());
    }
    if current.in_project {
        mark.in_project = Some(digest.clone());
    }
    mark.so_far = Some((digest, so_far as u32));
    if copy.is_from_project(&path) {
        mark.at_ms = now_ms;
        mark.read = true;
    }
    let mut effect = Effect::new(RunStepKind::Read, step, tell).at(&path);
    effect.marks = vec![(path, mark)];
    Ok(effect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_is_described_in_a_way_all_providers_accept() {
        for tool in tools() {
            let input = &tool.input;
            assert_eq!(input["type"], "object", "{}", tool.name);
            assert_eq!(input["additionalProperties"], false, "{}", tool.name);
            let properties = input["properties"].as_object().unwrap();
            assert_eq!(
                input["required"].as_array().unwrap().len(),
                properties.len()
            );
            let text = input.to_string();
            for word in ["$ref", "$schema", "default", "format", "title"] {
                assert!(
                    !text.contains(&format!("\"{word}\"")),
                    "{} {word}",
                    tool.name
                );
            }
        }
    }

    #[test]
    fn an_agents_words_can_not_change_how_the_page_reads() {
        let words = " a\u{202e}b\u{1b}[31m\nc\u{3164}\u{e0041} ✔\u{fe0f} ";
        assert_eq!(said(words, 100).0, "ab[31m\nc ✔\u{fe0f}");
        assert_eq!(said("abcdef", 3).0, "abc…");
    }

    #[test]
    fn a_long_line_is_cut_around_what_was_found() {
        let line = format!("{}needle{}", "é".repeat(500), "b".repeat(500));
        let part = around(&line, line.find("needle").unwrap());
        assert!(part.contains("needle") && part.chars().count() <= LINE_CHARS + 2);
    }
}
