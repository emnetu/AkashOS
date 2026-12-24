//! What a question to the person carries, whether it still holds, and what an answer does.

use std::collections::{BTreeMap, BTreeSet};

use akash_diff::diff_text;
use akash_proto::{
    DiffHunk, DiffLine, DiffLineKind, QuestionId, QuestionState, RunChoice, RunFinding, RunLines,
    RunPlace, RunQuestion, RunReply, RunStepKind, Said,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    copy::{Changed, Copy, No, Text, Tried, Trouble, now_in, path_of},
    store::{digest, digest_of},
    tools::{Effect, LINE_CHARS, Then, around, clean, edit, lines_of, said, write},
    unseen::blank,
};

pub(crate) const TEXT: usize = 600;
const CHOICES: usize = 4;
const FOUND: usize = 6;
/// Lines before and after the one that proves a finding. An agent sometimes misses it by one.
const AROUND: usize = 2;
/// A longer one takes more room than it is worth.
const AROUND_CHARS: usize = 120;
/// Files that one choice can change.
const EDITS: usize = 8;
/// Lines that one choice can take away or write. All of them are shown, none is cut.
const EDIT_LINES: usize = 40;
const OLD_BYTES: usize = 16 << 10;
const GAP: &str = "___";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct AskPerson {
    /// What you are working on, for someone who has been away for an hour.
    doing: String,
    /// The answer as one sentence, with ___ where the part is missing that you don't know.
    /// For example "On Saturdays the shop closes at ___."
    sentence: String,
    /// The file the question is about. Empty if it is about none.
    #[serde(default)]
    path: String,
    /// The line in that file, counted from 1. 0 if there is no file.
    #[serde(default)]
    line: usize,
    /// What you found out that matters for the answer. At most six.
    #[serde(default)]
    found: Vec<Finding>,
    /// At most four ways to fill the gap, the one you would take first. The person can
    /// always use their own words. Empty if only words can answer.
    #[serde(default)]
    choices: Vec<Choice>,
    /// Why you would take the first choice, in one sentence. Then the person can also leave
    /// it to you. Empty if only the person can know or decide it.
    #[serde(default)]
    why_first: String,
    /// What can't go on without the answer, and what happens if nobody answers.
    waiting: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Finding {
    /// One sentence.
    pub says: String,
    /// The file that shows it. Empty if no file does. The person then sees it as a guess.
    #[serde(default)]
    path: String,
    /// The one line that proves it, such as the condition or the value, not the line where
    /// its function begins. Counted from 1. 0 if there is no file.
    #[serde(default)]
    line: usize,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Choice {
    /// The words that fill the gap.
    answer: String,
    /// What this costs or means, in one sentence.
    effect: String,
    /// The lines this answer changes, if you know them already. The person sees them, and
    /// they are in your copy as soon as this answer is chosen. At most eight, each in
    /// another file and all of them small. Empty if you will work it out afterwards.
    #[serde(default)]
    edits: Vec<Edit>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Edit {
    path: String,
    /// The text to replace, exactly as it is in the file and there only once. Empty if the
    /// file is new.
    #[serde(default)]
    old: String,
    /// What takes its place.
    new: String,
}

/// A question before it has an id and a time.
#[derive(Clone)]
pub(crate) struct Asked {
    pub question: RunQuestion,
    pub asking: Asking,
}

/// What is kept about an open question besides what the person sees.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Asking {
    /// For each choice, exactly the changes that are shown with it.
    pub edits: Vec<Vec<Edit>>,
    /// The project's files it rests on, each with its version. `None` when there was none.
    pub rests_on: BTreeMap<String, Option<String>>,
}

pub(crate) fn ask(copy: &Copy, input: AskPerson) -> Tried<Effect> {
    let Some((before, after)) = gap(&input.sentence) else {
        return Err(unclear(
            "Write the answer as one sentence with exactly one gap, ___, for the part you \
             don't know. For example: On Saturdays the shop closes at ___.",
        ));
    };
    if ![&input.doing, &input.sentence, &input.waiting]
        .iter()
        .all(|text| short(text))
    {
        return Err(unclear(
            "The person may have been away for an hour. Say what you are doing, what is \
             missing and what waits for the answer, each with 1 to 600 characters.",
        ));
    }
    let each = |choice: &Choice| short(&choice.answer) && short(&choice.effect);
    if input.choices.len() > CHOICES || !input.choices.iter().all(each) {
        return Err(unclear(
            "Give at most four choices, and say for each one what it costs or means.",
        ));
    }
    if input.found.len() > FOUND || !input.found.iter().all(|found| short(&found.says)) {
        return Err(unclear(
            "Give at most six things you found out, each as one sentence.",
        ));
    }

    let mut rests_on = BTreeMap::new();
    let place = show(copy, &input.path, input.line, 3, &mut rests_on)?;
    let found = shown(copy, &input.found, &mut rests_on)?;

    let (mut choices, mut edits) = (Vec::new(), Vec::new());
    for mut choice in input.choices {
        for edit in &mut choice.edits {
            edit.path = path_of(&edit.path)?;
        }
        choices.push(RunChoice {
            answer: said(&choice.answer, TEXT),
            effect: said(&choice.effect, TEXT),
            writes: writes(copy, &choice.edits, &mut rests_on)?,
            picture: None,
        });
        edits.push(choice.edits);
    }
    let suggestion = said(&input.why_first, TEXT);
    let question = RunQuestion {
        question_id: QuestionId(String::new()),
        first: QuestionId(String::new()),
        cause: String::new(),
        asked_ms: 0,
        doing: said(&input.doing, TEXT),
        before: Said(clean(before.trim_start(), TEXT)),
        after: Said(clean(after.trim_end(), TEXT)),
        place,
        found,
        suggestion: (!suggestion.0.is_empty() && !choices.is_empty()).then_some(suggestion),
        choices,
        waiting: said(&input.waiting, TEXT),
        outdated: Vec::new(),
        state: QuestionState::Open,
    };
    let mut effect = Effect::new(RunStepKind::Asked, "Asked you something.", "");
    if let Some(place) = &question.place {
        effect = effect.at(&place.path);
    }
    effect.said = Some(said(&input.sentence, TEXT));
    effect.then = Then::Ask(Box::new(Asked {
        question,
        asking: Asking { edits, rests_on },
    }));
    Ok(effect)
}

pub(crate) fn short(text: &str) -> bool {
    text.chars().count() <= TEXT && !blank(text)
}

/// The lines an agent points at, and the project's file they rest on.
pub(crate) fn show(
    copy: &Copy,
    path: &str,
    line: usize,
    context: usize,
    rests_on: &mut BTreeMap<String, Option<String>>,
) -> Tried<Option<RunPlace>> {
    if path.is_empty() {
        return Ok(None);
    }
    let path = path_of(path)?;
    let (current, text) = copy.text(&path)?;
    let count = text.plain.lines().count();
    if line == 0 || line > count {
        return Err(No::new(
            &path,
            "Pointed at a line that this file doesn't have.",
            format!("This file has {}.", lines_of(count)),
        )
        .into());
    }
    let place = excerpt(&path, &text.plain, line, context);
    if current.in_project {
        rests_on.insert(path, current.side.digest().map(str::to_owned));
    }
    Ok(Some(place))
}

/// What an agent found out, each with the line that shows it and those around it.
pub(crate) fn shown(
    copy: &Copy,
    found: &[Finding],
    rests_on: &mut BTreeMap<String, Option<String>>,
) -> Tried<Vec<RunFinding>> {
    let finding = |found: &Finding| {
        Ok(RunFinding {
            says: said(&found.says, TEXT),
            place: show(copy, &found.path, found.line, AROUND, rests_on)?.map(closer),
        })
    };
    found.iter().map(finding).collect()
}

fn unclear(tell: &str) -> Trouble {
    No {
        tell: tell.into(),
        step: "Wanted to ask something the person couldn't have answered.".into(),
        ..No::default()
    }
    .into()
}

fn gap(sentence: &str) -> Option<(&str, &str)> {
    let (before, after) = sentence.split_once(GAP)?;
    let after = after.trim_start_matches('_');
    let said_something = !blank(before) || !blank(after);
    (said_something && !after.contains(GAP)).then_some((before, after))
}

/// The sentence with its gap.
pub(crate) fn sentence(question: &RunQuestion) -> String {
    format!("{}…{}", question.before.0, question.after.0)
}

/// Equal for questions of any run that the same answer fits. Whatever differs in what the
/// person sees of the answers, even the line, makes it another one.
pub(crate) fn cause(project: &str, question: &RunQuestion) -> String {
    let place = question.place.as_ref();
    let asks = (
        project,
        place.map(|place| (&place.path, place.line, &place.lines)),
        (&question.before, &question.after),
        &question.choices,
        question.suggestion.is_some(),
    );
    digest_of(&asks)
}

/// Whether both ask for the same thing, so that the person can go on where they were.
pub(crate) fn same(one: &RunQuestion, other: &RunQuestion) -> bool {
    let place = |question: &RunQuestion| question.place.as_ref().map(|place| place.path.clone());
    (&one.before, &one.after) == (&other.before, &other.after)
        || place(one).is_some() && place(one) == place(other)
}

fn excerpt(path: &str, text: &str, line: usize, context: usize) -> RunPlace {
    let first = line.saturating_sub(context).max(1);
    let lines = text
        .lines()
        .skip(first - 1)
        .take(line + context + 1 - first);
    RunPlace {
        path: path.into(),
        line: line as u32,
        first_line: first as u32,
        lines: lines.map(|line| around(line, 0)).collect(),
    }
}

/// Leaves out the lines around it from a long one on, and empty ones at both ends.
fn closer(mut place: RunPlace) -> RunPlace {
    fn reach<'a>(lines: impl Iterator<Item = &'a String>) -> usize {
        let short = lines.take_while(|line| line.chars().count() <= AROUND_CHARS);
        let says = short.zip(1..).filter(|(line, _)| !blank(line));
        says.last().map_or(0, |(_, count)| count)
    }
    let at = (place.line - place.first_line) as usize;
    let before = reach(place.lines[..at].iter().rev());
    let after = reach(place.lines[at + 1..].iter());
    place.lines.truncate(at + 1 + after);
    place.lines.drain(..at - before);
    place.first_line = place.line - before as u32;
    place
}

/// Makes these changes in `copy`, one after the other. Nothing is stored.
pub(crate) fn make(copy: &mut Copy, edits: &[Edit]) -> Tried<Vec<Effect>> {
    let mut effects = Vec::new();
    for Edit { path, old, new } in edits {
        let effect = if !old.is_empty() {
            edit(copy, path, old, new)?
        } else if copy.current(path)?.is_none() {
            write(copy, path, new)?
        } else {
            return Err(No::new(
                path,
                "Wanted to add a file that is already there.",
                "This file is already there. Say which text in it an answer replaces.",
            )
            .into());
        };
        match effect.changed.as_ref().and_then(|c| c.change.clone()) {
            Some(change) => copy.changes.insert(path.clone(), change),
            None => copy.changes.remove(path),
        };
        effects.push(effect);
    }
    Ok(effects)
}

/// The lines these changes take away and write, and the project's files they build on.
fn writes(
    copy: &Copy,
    edits: &[Edit],
    rests_on: &mut BTreeMap<String, Option<String>>,
) -> Tried<Vec<RunLines>> {
    let files: BTreeSet<&str> = edits.iter().map(|edit| edit.path.as_str()).collect();
    if edits.len() > EDITS || files.len() < edits.len() {
        return Err(unclear(
            "A choice can change at most eight files, and each of them in one place.",
        ));
    }
    let mut shown = Vec::new();
    for effect in make(&mut copy.clone(), edits)? {
        let Some(changed) = effect.changed else {
            continue;
        };
        if changed.first {
            rests_on.insert(changed.path.clone(), changed.was.as_deref().map(digest));
        }
        shown.push(lines(&changed));
    }
    let count: usize = shown.iter().map(|s| s.was.len() + s.becomes.len()).sum();
    let mut written = shown.iter().flat_map(|shown| &shown.becomes);
    if count > EDIT_LINES
        || written.any(|line| line.chars().count() > LINE_CHARS)
        || edits.iter().any(|edit| edit.old.len() > OLD_BYTES)
    {
        return Err(unclear(
            "The person sees every line a choice changes, so it can have at most 40 of them, \
             each with at most 300 characters. Leave out larger changes and make them after \
             the answer.",
        ));
    }
    Ok(shown)
}

fn plain(data: Option<&[u8]>) -> String {
    data.and_then(Text::of)
        .map_or_else(String::new, |text| text.plain)
}

fn lines(changed: &Changed) -> RunLines {
    let (was, becomes) = (plain(changed.was.as_deref()), plain(changed.now.as_deref()));
    let was: Vec<&str> = match changed.was {
        Some(_) => was.split('\n').collect(),
        None => Vec::new(),
    };
    let becomes: Vec<&str> = match changed.now {
        Some(_) => becomes.split('\n').collect(),
        None => Vec::new(),
    };
    let same = was.iter().zip(&becomes).take_while(|(a, b)| a == b).count();
    let left = was.len().min(becomes.len()) - same;
    let ends = was.iter().rev().zip(becomes.iter().rev());
    let tail = ends.take(left).take_while(|(a, b)| a == b).count();
    let mut becomes = becomes[same..becomes.len() - tail].to_vec();
    if was.is_empty() && becomes.last() == Some(&"") {
        becomes.pop();
    }
    RunLines {
        path: changed.path.clone(),
        line: same as u32 + 1,
        was: was[same..was.len() - tail]
            .iter()
            .map(|line| around(line, 0))
            .collect(),
        becomes: becomes.into_iter().map(str::to_owned).collect(),
    }
}

pub(crate) enum Look {
    Holds,
    /// All of it is still there, but not in the same lines.
    Moved(Box<RunQuestion>, Asking),
    /// These files don't have any more what it shows.
    Gone(Vec<String>),
}

/// Whether the project still has what an open question shows. Another change in the same
/// file doesn't trouble anyone.
pub(crate) fn look_again(copy: &Copy, question: &RunQuestion, asking: &Asking) -> Look {
    let (mut question, mut asking) = (question.clone(), asking.clone());
    let mut gone = BTreeSet::new();
    let mut changed = false;
    for (path, version) in &mut asking.rests_on {
        // Not being able to tell is no reason either.
        let Ok(now) = now_in(copy.project, path) else {
            continue;
        };
        let now = now.map(|(data, _)| data);
        let other = now.as_deref().map(digest);
        if other == *version {
            continue;
        }
        *version = other;
        changed = true;
        let text = plain(now.as_deref());
        let found = question.found.iter_mut().filter_map(|f| f.place.as_mut());
        let mut places = question.place.iter_mut().chain(found);
        if places.any(|place| place.path == *path && !follow(place, &text)) {
            gone.insert(path.clone());
        }
    }
    if !changed {
        return Look::Holds;
    }
    for (choice, edits) in question.choices.iter_mut().zip(&asking.edits) {
        match writes(copy, edits, &mut BTreeMap::new()) {
            Ok(now) => {
                for (now, shown) in now.iter().zip(&choice.writes) {
                    if (&now.was, &now.becomes) != (&shown.was, &shown.becomes) {
                        gone.insert(now.path.clone());
                    }
                }
                choice.writes = now;
            }
            Err(Trouble::No(no)) => gone.extend(no.path),
            Err(Trouble::Broken(_)) => return Look::Holds,
        }
    }
    if gone.is_empty() {
        Look::Moved(Box::new(question), asking)
    } else {
        Look::Gone(gone.into_iter().collect())
    }
}

/// Finds the shown lines in `text`, wherever they are now.
fn follow(place: &mut RunPlace, text: &str) -> bool {
    let lines: Vec<String> = text.lines().map(|line| around(line, 0)).collect();
    let blocks = lines.windows(place.lines.len().max(1)).zip(1..);
    let found = blocks.filter(|(block, _)| *block == place.lines);
    let Some((_, first)) = found.min_by_key(|(_, first)| place.first_line.abs_diff(*first)) else {
        return false;
    };
    place.line = first + place.line - place.first_line;
    place.first_line = first;
    true
}

/// Where the agent changed the line it had asked about, or put something right next to it.
/// A deleted file has no such place.
pub(crate) fn used(question: &RunQuestion, changed: &Changed) -> Option<RunPlace> {
    let place = question.place.as_ref()?;
    let now = changed.now.as_deref()?;
    if place.path != changed.path {
        return None;
    }
    let (was, now) = (plain(changed.was.as_deref()), plain(Some(now)));
    let asked = asked_line(place, &was)?;
    let hunks = diff_text(&was, &now).ok()?;
    let line = hunks.iter().find_map(|hunk| touches(hunk, asked))? as usize;
    let line = line.min(now.lines().count()).max(1);
    Some(excerpt(&changed.path, &now, line, 3))
}

/// The line asked about, also when the lines around it are different by now. Then it must
/// be the only one of its kind.
fn asked_line(place: &RunPlace, text: &str) -> Option<u32> {
    let mut place = place.clone();
    if follow(&mut place, text) {
        return Some(place.line);
    }
    let asked = place.lines.get((place.line - place.first_line) as usize)?;
    let lines = text.lines().zip(1..);
    let mut same = lines.filter(|(line, _)| around(line, 0) == *asked);
    let (_, line) = same.next()?;
    same.next().is_none().then_some(line)
}

/// The line in the new text, if this part of a comparison touches `asked` in the old one.
fn touches(hunk: &DiffHunk, asked: u32) -> Option<u32> {
    let context = |line: &DiffLine| line.kind == DiffLineKind::Context;
    let (mut old, mut new) = (hunk.old_start, hunk.new_start);
    for block in hunk.lines.chunk_by(|a, b| context(a) == context(b)) {
        let removed = block.iter().filter(|line| line.old_line.is_some()).count() as u32;
        let added = block.iter().filter(|line| line.new_line.is_some()).count() as u32;
        let touched = match removed {
            0 => asked == old || asked + 1 == old,
            _ => (old..old + removed).contains(&asked),
        };
        if touched && !context(&block[0]) {
            return Some(new + (asked.saturating_sub(old)).min(added.saturating_sub(1)));
        }
        old += removed;
        new += added;
    }
    None
}

/// The place an answer changed when AkashOS wrote its lines, in the file asked about if
/// that is one of them.
pub(crate) fn written(question: &RunQuestion, effects: &[Effect]) -> Option<RunPlace> {
    let asked = question.place.as_ref().map(|place| place.path.as_str());
    let changes = || effects.iter().filter_map(|effect| effect.changed.as_ref());
    let changed = changes()
        .find(|changed| Some(changed.path.as_str()) == asked)
        .or_else(|| changes().next())?;
    let text = plain(changed.now.as_deref());
    let line = (lines(changed).line as usize).min(text.lines().count().max(1));
    Some(excerpt(&changed.path, &text, line, 3))
}

/// How the answer begins when the person took one of the choices.
pub(crate) fn chose(choice: usize) -> String {
    format!("The person chose answer {}: ", choice + 1)
}

pub(crate) const LEFT_TO_AGENT: &str = "The person leaves it to you, so your first answer counts: ";

/// The choice an answer takes, if it takes one.
pub(crate) fn choice_of(answer: &RunReply) -> Option<usize> {
    match answer {
        RunReply::Choice { choice } => Some(*choice as usize),
        RunReply::Agent => Some(0),
        RunReply::Words { .. } => None,
    }
}

/// What the agent hears. `made` is what became of the changes that came with the answer.
pub(crate) fn told(
    question: &RunQuestion,
    answer: &RunReply,
    made: Option<Result<(), String>>,
) -> String {
    let words = |choice: usize| {
        let choice = question.choices.get(choice);
        choice.map_or("", |choice| choice.answer.0.as_str())
    };
    let mut text = match answer {
        RunReply::Choice { choice } => chose(*choice as usize) + words(*choice as usize),
        RunReply::Agent => LEFT_TO_AGENT.to_owned() + words(0),
        RunReply::Words { text } => format!("The person answered: {text}"),
    };
    match made {
        Some(Ok(())) => text.push_str("\nThe changes you listed for it are in your copy now."),
        Some(Err(why)) => text.push_str(&format!(
            "\nThe changes you listed for it are not in your copy, so make them yourself: {why}"
        )),
        None => {}
    }
    if !question.outdated.is_empty() {
        text.push_str(&format!(
            "\nThe project has changed since you asked. Look again before you use the answer: {}",
            question.outdated.join(", ")
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_has_exactly_one_gap() {
        let closes = "The shop closes at ___.";
        assert_eq!(gap(closes), Some(("The shop closes at ", ".")));
        assert_eq!(gap("_____ closes"), Some(("", " closes")));
        for none in ["When does it close?", "___", " ___ ", "from ___ to ___"] {
            assert_eq!(gap(none), None, "{none}");
        }
    }

    #[test]
    fn a_finding_brings_the_lines_around_it_but_no_long_ones_and_no_empty_ends() {
        let shown = |text: &str, line| {
            let place = closer(excerpt("page.md", text, line, AROUND));
            (place.first_line, place.line, place.lines.join("|"))
        };
        let long = "x".repeat(AROUND_CHARS + 1);
        for (text, line, first, lines) in [
            ("a\nb\nc\nd\ne\nf\n".into(), 3, 1, "a|b|c|d|e".into()),
            ("a\nb\nc\nd\n".into(), 1, 1, "a|b|c".into()),
            ("a\nb\nc\nd\n".into(), 4, 2, "b|c|d".into()),
            ("a\n\nc\n\ne\n".into(), 3, 1, "a||c||e".into()),
            ("\n \nc\nd\n\n".into(), 3, 3, "c|d".into()),
            (format!("a\n{long}\nc\nd\n{long}\n"), 3, 3, "c|d".into()),
            (format!("a\n{long}\nc\n"), 2, 1, format!("a|{long}|c")),
        ] {
            assert_eq!(shown(&text, line), (first, line as u32, lines), "{text}");
        }
    }

    fn changed(was: &str, now: &str) -> Changed {
        Changed {
            path: "hours.toml".into(),
            count: 1,
            change: None,
            first: true,
            was: Some(was.into()),
            now: Some(now.into()),
        }
    }

    #[test]
    fn a_choice_shows_exactly_the_lines_that_differ() {
        let shown = |was, now| {
            let shown = lines(&changed(was, now));
            (shown.line, shown.was.join("|"), shown.becomes.join("|"))
        };
        let of = |line, was: &str, now: &str| (line, was.to_owned(), now.to_owned());
        assert_eq!(shown("a\nb\nc\n", "a\nB\nc\n"), of(2, "b", "B"));
        assert_eq!(shown("a\nb\n", "a\nb\nc\n"), of(3, "", "c"));
        assert_eq!(shown("a\na\n", "a\n"), of(2, "a", ""));
        let mut new = changed("", "a\nb\n");
        new.was = None;
        assert_eq!(lines(&new).becomes, ["a", "b"]);
        assert!(lines(&new).was.is_empty());
    }

    #[test]
    fn an_answer_counts_as_used_only_where_the_question_was() {
        let was = "monday = 7\nsaturday = 7\nsunday = 0\n";
        let mut question = RunQuestion {
            question_id: QuestionId("1".into()),
            first: QuestionId("1".into()),
            cause: String::new(),
            asked_ms: 0,
            doing: Said(String::new()),
            before: Said(String::new()),
            after: Said(String::new()),
            place: Some(excerpt("hours.toml", was, 2, 3)),
            found: Vec::new(),
            choices: Vec::new(),
            suggestion: None,
            waiting: Said(String::new()),
            outdated: Vec::new(),
            state: QuestionState::Open,
        };
        let line =
            |was: &str, now: &str| used(&question, &changed(was, now)).map(|place| place.line);
        let beside = "monday = 8\nsaturday = 7\nsunday = 0\n";
        assert_eq!(line(was, beside), None);
        assert_eq!(line(beside, &beside.replace("y = 7", "y = 13")), Some(2));
        let moved = format!("tuesday = 7\n{was}");
        assert_eq!(
            line(&moved, &moved.replace("saturday = 7", "a\nb")),
            Some(3)
        );
        let below = was.replace("sunday", "# Until noon\nsunday");
        assert_eq!(line(was, &below), Some(3));
        assert_eq!(line(was, "monday = 7\n"), Some(1));
        let twice = "saturday = 7\nsaturday = 7\n";
        assert_eq!(line(twice, "saturday = 8\nsaturday = 7\n"), None);
        question.place = None;
        assert_eq!(used(&question, &changed(was, &below)), None);
    }
}
