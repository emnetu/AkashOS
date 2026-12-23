//! What an agent says when it hands over its work: one sentence for each thing the person
//! gets, with the changed places behind it.
//!
//! The agent names the places. Whether they are there, which of them no sentence names and
//! which sentences hang together is worked out here, never taken from the agent.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    ops::Range,
};

use akash_proto::{
    MayChange, RunChangeKind, RunFinding, RunId, RunNotDone, RunSentence, RunStepKind, RunsLater,
    Said,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    Result,
    blocks::{BLOCKS, Compared, Data, Edits, lines},
    copy::{Copy, No, Tried, below},
    later::runs_later,
    question::{Finding, shown},
    store::{Store, Versions, digest_of},
    tools::{Effect, SAID, Then, lines_of, said},
    unseen::blank,
};

const SENTENCES: usize = 30;
const NOT_DONE: usize = 20;
const FOUND: usize = 20;
const SENTENCE: usize = 300;
const NOTE: usize = 1000;
/// Bytes of the list that shows an agent what it changed. The rest are only numbers.
const LIST_BYTES: usize = 24 << 10;
/// What the list shows of each side of a place.
const LIST_LINES: usize = 3;
const LIST_CHARS: usize = 120;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Finish {
    /// What you changed, what you left open and what the person should check, in a few
    /// plain sentences. Say it if you could not do something.
    report: String,
    /// One sentence for each thing the person gets. Empty the first time you use finish,
    /// because you don't have the numbers of your places yet.
    #[serde(default)]
    sentences: Vec<Sentence>,
    /// What the task asks for and you didn't do or could not find out. Empty if you did all
    /// of it.
    #[serde(default)]
    not_done: Vec<NotDone>,
    /// What you found out that the person should know, each with the line that shows it. For
    /// a question, what your answer rests on. Empty if there is nothing.
    #[serde(default)]
    found: Vec<Finding>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Sentence {
    /// What is true as soon as its places are in the project, for someone who uses it. For
    /// example "On Saturdays the shop closes at 4 pm."
    says: String,
    /// What was true before. Empty if that says nothing new.
    #[serde(default)]
    was: String,
    /// What the person should know before they accept it. Empty if there is nothing.
    #[serde(default)]
    note: String,
    /// Why you did it although the task doesn't ask for it. Empty if it does.
    #[serde(default)]
    unasked: String,
    /// The numbers of the places that make it true.
    #[serde(default)]
    places: Vec<usize>,
    /// Files or folders in which all places belong to it, instead of their numbers.
    #[serde(default)]
    files: Vec<String>,
    /// Other sentences it can't be true without, counted from 1 in the order you give them.
    #[serde(default)]
    needs: Vec<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NotDone {
    says: String,
    /// Why not, in one sentence.
    why: String,
}

/// Everything an agent changed, place by place. A place is what a review calls a block.
pub(crate) struct Places {
    pub files: Vec<ChangedFile>,
    /// Stands for exactly these places in this order.
    pub digest: String,
}

pub(crate) struct ChangedFile {
    pub path: String,
    pub versions: Versions,
    pub edits: Edits,
    /// Its places, counted from 0 across all files.
    pub places: Range<usize>,
}

/// What an agent said about its change. It counts only for exactly these places.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Handed {
    pub of: String,
    pub sentences: Vec<RunSentence>,
    pub not_done: Vec<RunNotDone>,
    #[serde(default)]
    pub found: Vec<RunFinding>,
}

/// The agent has the numbers of its places, and hasn't changed anything since.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Listed {
    of: String,
    report: Said,
    #[serde(default)]
    files: usize,
    #[serde(default)]
    places: usize,
}

/// The end of its work.
pub(crate) struct Finished {
    pub report: Said,
    pub handed: Handed,
    pub because: String,
}

impl Listed {
    /// For an agent that took the list for the end.
    pub fn finished(self) -> Finished {
        let handed = Handed {
            of: self.of,
            sentences: Vec::new(),
            not_done: Vec::new(),
            found: Vec::new(),
        };
        Finished {
            because: because(&handed, self.files, self.places),
            report: self.report,
            handed,
        }
    }
}

impl Handed {
    /// The places that no sentence names.
    pub fn unsaid(&self, places: usize) -> Vec<u32> {
        let named = self.sentences.iter().flat_map(|sentence| &sentence.blocks);
        let named: BTreeSet<u32> = named.copied().collect();
        (0..places as u32)
            .filter(|place| !named.contains(place))
            .collect()
    }
}

pub(crate) fn finish(copy: &Copy, input: Finish, listed: bool) -> Tried<Effect> {
    let report = said(&input.report, SAID);
    if report.0.is_empty() {
        return Err(No {
            tell: "Say in the report what you changed and what is left.".into(),
            step: "Wanted to finish without a report.".into(),
            ..No::default()
        }
        .into());
    }
    let places = Places::of(copy.store, copy.run)?;
    if !listed && places.count() > 0 {
        let mut effect = Effect::new(
            RunStepKind::Looked,
            "Went through its own changes before handing over.",
            places.list(),
        );
        effect.then = Then::Listed(Listed {
            files: places.files.len(),
            places: places.count(),
            of: places.digest,
            report,
        });
        return Ok(effect);
    }
    let long = |found: &Finding| blank(&found.says) || long(&found.says, SENTENCE);
    let handed = match input.found.len() > FOUND || input.found.iter().any(long) {
        true => Err(format!(
            "Give at most {FOUND} things you found, each with 1 to {SENTENCE} characters."
        )),
        false => places.hand_over(input.sentences, input.not_done),
    };
    let mut handed = handed.map_err(|tell| No {
        tell,
        step: "What it said didn't fit what it changed, so it has to say it again.".into(),
        ..No::default()
    })?;
    handed.found = shown(copy, &input.found, &mut BTreeMap::new())?;
    let because = match copy.may {
        MayChange::Nothing if places.count() == 0 => answered(&handed),
        _ => because(&handed, places.files.len(), places.count()),
    };
    let mut effect = Effect::new(
        RunStepKind::Finished,
        "Finished and handed over its work.",
        "Your work is with the person now. Stop here.",
    );
    effect.said = Some(report.clone());
    effect.then = Then::Finish(Box::new(Finished {
        because,
        report,
        handed,
    }));
    Ok(effect)
}

/// What a run did that isn't in the project, and where it is.
pub(crate) fn in_its_copy(files: usize) -> String {
    let changed = match files {
        0 => return "It changed nothing. Your project is untouched.".into(),
        1 => "1 file".into(),
        n => format!("{n} files"),
    };
    format!("It changed {changed} in its copy. Your project is untouched.")
}

fn answered(handed: &Handed) -> String {
    let left = match handed.not_done.len() {
        0 => String::new(),
        1 => " It says that it could not find out 1 thing.".into(),
        n => format!(" It says that it could not find out {n} things."),
    };
    format!("It looked into your question. Your project is untouched.{left}")
}

fn long(text: &str, limit: usize) -> bool {
    text.trim().chars().count() > limit
}

fn because(handed: &Handed, files: usize, places: usize) -> String {
    let mut text = in_its_copy(files);
    let unsaid = handed.unsaid(places).len();
    let _ = match (handed.sentences.len(), unsaid) {
        (_, 0) => Ok(()),
        (0, 1) => write!(text, " Its report doesn't say what that change is for."),
        (0, _) => write!(text, " Its report doesn't say what each change is for."),
        _ => write!(
            text,
            " Its report leaves out {unsaid} of its {places} changes."
        ),
    };
    let _ = match handed.not_done.len() {
        0 => Ok(()),
        1 => write!(text, " It says that 1 thing isn't done."),
        n => write!(text, " It says that {n} things aren't done."),
    };
    text
}

impl Places {
    pub fn of(store: &Store, run: &RunId) -> Result<Self> {
        let mut files = Vec::new();
        for path in store.changes(run)?.into_keys() {
            // An agent at work may have put it back since.
            if let Some(versions) = store.versions(run, &path)? {
                files.push((path, versions));
            }
        }
        Ok(Self::new(files))
    }

    fn new(files: Vec<(String, Versions)>) -> Self {
        let (mut room, mut count) = (BLOCKS, 0);
        let files = files.into_iter().map(|(path, versions)| {
            let (start, agent) = (versions.start.as_deref(), versions.agent.as_deref());
            let edits = Edits::between(start, agent).within(&mut room);
            let first = count;
            count += edits.blocks().len();
            ChangedFile {
                path,
                versions,
                edits,
                places: first..count,
            }
        });
        let files: Vec<ChangedFile> = files.collect();
        let places: Vec<_> = files
            .iter()
            .map(|file| {
                let change = &file.versions.change;
                let sides = [change.start.digest(), change.agent.digest()];
                (&file.path, sides, &file.edits)
            })
            .collect();
        let digest = digest_of(&places);
        Self { files, digest }
    }

    pub fn count(&self) -> usize {
        self.files.last().map_or(0, |file| file.places.end)
    }

    /// What the agent gets, so that it can name its places.
    fn list(&self) -> String {
        let mut text = String::from(
            "These are the places you changed. Put back what the task doesn't need. Then use \
             finish again and say one sentence for each thing the person gets, with the numbers \
             of the places that make it true. The person sees a place that no sentence names \
             as something nobody asked for.\n",
        );
        for file in &self.files {
            file.list(&mut text);
        }
        text
    }

    /// The error is for the agent.
    fn hand_over(
        &self,
        sentences: Vec<Sentence>,
        not_done: Vec<NotDone>,
    ) -> std::result::Result<Handed, String> {
        if sentences.len() > SENTENCES || not_done.len() > NOT_DONE {
            return Err(format!(
                "Give at most {SENTENCES} sentences and {NOT_DONE} things that aren't done."
            ));
        }
        if self.files.is_empty() && !sentences.is_empty() {
            return Err(
                "You changed nothing, so nothing is different because of you. Leave the \
                        sentences empty and use the report."
                    .into(),
            );
        }
        let count = sentences.len();
        let mut named = Vec::new();
        for (sentence, number) in sentences.iter().zip(1..) {
            if blank(&sentence.says) {
                return Err(format!("Sentence {number} is empty."));
            }
            if long(&sentence.says, SENTENCE)
                || long(&sentence.was, SENTENCE)
                || long(&sentence.note, NOTE)
                || long(&sentence.unasked, NOTE)
            {
                return Err(format!(
                    "Sentence {number} is too long. Use at most {SENTENCE} characters each for \
                     says and was, and {NOTE} for note and unasked."
                ));
            }
            let other = |need: &usize| (1..=count).contains(need) && *need != number;
            if let Some(need) = sentence.needs.iter().find(|need| !other(need)) {
                return Err(format!(
                    "Sentence {number} needs sentence {need}, and there is no other sentence \
                     with this number."
                ));
            }
            named.push(self.named(sentence, number)?);
        }
        let empty = |thing: &&NotDone| {
            let texts = [&thing.says, &thing.why];
            texts.iter().any(|text| blank(text) || long(text, SENTENCE))
        };
        if not_done.iter().any(|thing| empty(&thing)) {
            return Err(format!(
                "Say what isn't done and why, each with 1 to {SENTENCE} characters."
            ));
        }

        let needs = together(&sentences, &named);
        let maybe = |text: &str, limit| Some(said(text, limit)).filter(|text| !text.0.is_empty());
        let sentences = sentences.iter().zip(named).zip(needs);
        let not_done = not_done.iter().map(|thing| RunNotDone {
            says: said(&thing.says, SENTENCE),
            why: said(&thing.why, SENTENCE),
        });
        Ok(Handed {
            of: self.digest.clone(),
            sentences: sentences
                .map(|((sentence, places), needs)| RunSentence {
                    says: said(&sentence.says, SENTENCE),
                    was: maybe(&sentence.was, SENTENCE),
                    note: maybe(&sentence.note, NOTE),
                    unasked: maybe(&sentence.unasked, NOTE),
                    blocks: places.into_iter().map(|place| place as u32).collect(),
                    needs: needs.into_iter().map(|other| other as u32).collect(),
                })
                .collect(),
            not_done: not_done.collect(),
            found: Vec::new(),
        })
    }

    /// The places behind a sentence, counted from 0.
    fn named(
        &self,
        sentence: &Sentence,
        number: usize,
    ) -> std::result::Result<BTreeSet<usize>, String> {
        let count = self.count();
        let mut named = BTreeSet::new();
        for place in &sentence.places {
            if !(1..=count).contains(place) {
                return Err(format!(
                    "Sentence {number} names place {place}, but your places have the numbers 1 \
                     to {count}."
                ));
            }
            named.insert(place - 1);
        }
        for asked in &sentence.files {
            let path = asked.strip_prefix("./").unwrap_or(asked);
            let path = path.trim_end_matches('/');
            let inside = |file: &&ChangedFile| {
                !path.is_empty() && (file.path == path || below(path, &file.path))
            };
            let mut found = self.files.iter().filter(inside).peekable();
            if found.peek().is_none() {
                return Err(format!(
                    "Sentence {number} names {asked:?}, but you changed nothing there."
                ));
            }
            named.extend(found.flat_map(|file| file.places.clone()));
        }
        if named.is_empty() {
            return Err(format!(
                "Sentence {number} names no place. Give the numbers of the places that make it \
                 true, or put into the report what isn't about a change."
            ));
        }
        Ok(named)
    }
}

/// For each sentence, all others that have to go in together with it.
fn together(sentences: &[Sentence], named: &[BTreeSet<usize>]) -> Vec<BTreeSet<usize>> {
    let of = |(sentence, places): (&Sentence, &BTreeSet<usize>)| {
        let sharing = (0..).zip(named).filter(|(_, n)| !n.is_disjoint(places));
        let said = sentence.needs.iter().map(|need| need - 1);
        said.chain(sharing.map(|(at, _)| at)).collect()
    };
    let mut needs: Vec<BTreeSet<usize>> = sentences.iter().zip(named).map(of).collect();
    for through in 0..needs.len() {
        let further = needs[through].clone();
        let all = needs.iter_mut().filter(|needs| needs.contains(&through));
        all.for_each(|needs| needs.extend(&further));
    }
    for (at, needs) in needs.iter_mut().enumerate() {
        needs.remove(&at);
    }
    needs
}

impl ChangedFile {
    /// Against what the project has under this name.
    pub fn compared<'a>(&'a self, now: Data<'a>) -> Compared<'a> {
        let (start, agent) = (&self.versions.start, &self.versions.agent);
        Compared::new(start.as_deref(), agent.as_deref(), now, self.edits.clone())
    }

    /// What it does without being opened, once the agent's version is in the project.
    pub fn runs_later(&self) -> Option<RunsLater> {
        let (start, agent) = (&self.versions.start, &self.versions.agent);
        runs_later(&self.path, start.as_deref(), agent.as_deref())
    }

    fn list(&self, text: &mut String) {
        let start = lines(self.versions.start.as_deref());
        let agent = lines(self.versions.agent.as_deref());
        let mut places = self.places.clone();
        for edits in self.edits.blocks() {
            if text.len() > LIST_BYTES {
                break;
            }
            let number = places.next().unwrap_or_default() + 1;
            let _ = write!(text, "\n{number}. {}", self.path);
            let _ = match self.versions.change.kind() {
                RunChangeKind::Added => writeln!(text, ", a new file"),
                RunChangeKind::Deleted => writeln!(text, ", deleted"),
                RunChangeKind::Modified => writeln!(text, ", line {}", edits[0].new.start + 1),
            };
            let gone = edits.iter().flat_map(|edit| &start[edit.old.clone()]);
            let come = edits.iter().flat_map(|edit| &agent[edit.new.clone()]);
            some_of(gone, '-', text);
            some_of(come, '+', text);
        }
        let _ = match places.len() {
            0 => Ok(()),
            1 => writeln!(text, "\n{}. {}", places.end, self.path),
            _ => writeln!(
                text,
                "\n{} to {}. {}",
                places.start + 1,
                places.end,
                self.path
            ),
        };
    }
}

fn some_of<'a>(lines: impl Iterator<Item = &'a &'a str>, sign: char, text: &mut String) {
    let mut more = 0;
    for (at, line) in lines.enumerate() {
        if at < LIST_LINES {
            let mut chars = line.trim_end().chars();
            let part: String = chars.by_ref().take(LIST_CHARS).collect();
            let cut = chars.next().map_or("", |_| "…");
            let _ = writeln!(text, "{sign} {part}{cut}");
        } else {
            more += 1;
        }
    }
    if more > 0 {
        let _ = writeln!(text, "{sign} … {} more", lines_of(more));
    }
}

#[cfg(test)]
mod tests;
