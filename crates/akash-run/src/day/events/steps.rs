//! The steps of an agent, as a run shows them.

use akash_proto::{RunChange, RunChangeKind, RunId, RunStepKind};

use super::{Agent, Step, Story, Word};
use crate::day::{
    pictures,
    told::{self, Kind},
    when::Time,
};

/// Everything this agent does, also what `day.json` leaves out: that it read something, that it
/// wrote to somebody, and the checks between the ones that are written down.
pub fn of(story: &Story, agent: &Agent, words: &[Word]) -> Vec<(Time, Step)> {
    let added = story.added.steps.get(&agent.id).into_iter().flatten();
    let written = agent.steps.iter().chain(added).filter(|step| {
        story.happens(&agent.id, step.at) && !story.replaced(step.without.as_deref())
    });
    let mut steps: Vec<_> = written
        .map(|step| (step.at, one(story, agent, words, step)))
        .collect();

    let read = |at| {
        let mut steps = steps.iter();
        steps.any(|(then, step)| *then == at && step.kind == RunStepKind::Told)
    };
    let heard: Vec<_> = words
        .iter()
        .filter(|word| word.who == agent.id)
        .filter_map(|word| Some((word.read.filter(|at| !read(*at))?, word)))
        .collect();
    for (at, word) in heard {
        steps.push((at, reads(story, word.from.as_ref(), word.to_many)));
    }

    for letter in story.letters(agent) {
        steps.push((letter.at, wrote(story, &letter.to, &letter.text)));
    }

    if let Some(stuck) = &agent.stuck {
        for (&at, n) in stuck.tries.iter().zip(1..) {
            if !agent.steps.iter().any(|it| it.at == at) {
                steps.push((at, again(n, stuck)));
            }
        }
    }
    steps
}

/// It reads one message. `from` is `None` for the person.
pub fn reads(story: &Story, from: Option<&RunId>, to_many: bool) -> Step {
    let whose = match from {
        Some(from) => format!("{}'s message", name(story, &from.0)),
        None if to_many => "your message to everyone".into(),
        None => "your message".into(),
    };
    Step {
        run: from.cloned(),
        ..Step::new(RunStepKind::Told, format!("Read {whose}"))
    }
}

/// It writes to another agent or to the person.
pub fn wrote(story: &Story, to: &str, text: &str) -> Step {
    let to = story.agent(to);
    let name = to.map_or("you", |agent| agent.name.as_str());
    Step {
        said: Some(text.into()),
        run: to.map(|agent| agent.id.clone()),
        ..Step::new(RunStepKind::Said, format!("Wrote to {name}"))
    }
}

/// Its last step. Without one when what it said or opened last tells it already.
pub fn finished(story: &Story, agent: &Agent, state: &told::State) -> Option<Step> {
    let mut steps = agent.steps.iter().filter(|step| step.at == state.at);
    if steps.any(|step| matches!(step.kind, Kind::Say | Kind::Open)) {
        return None;
    }
    let mut step = Step::new(RunStepKind::Finished, state.why.clone()?);
    step.said = story.report(agent, state.at);
    Some(step)
}

fn name<'a>(story: &'a Story, who: &'a str) -> &'a str {
    story.agent(who).map_or(who, |agent| agent.name.as_str())
}

/// The same check once more, waiting longer and longer.
fn again(n: u32, stuck: &told::Stuck) -> Step {
    let waits = match n {
        1..=3 => 90,
        4..=7 => 100,
        8..=11 => 30 + 10 * n,
        _ => 150,
    };
    let same = stuck.same_line.as_deref().unwrap_or_default();
    let mut step = Step::new(RunStepKind::Looked, "Checked again: no");
    step.shows = Some(format!(
        "try {n}\nopen the game, wait {waits} seconds, listen\n{same}\nheard: nothing"
    ));
    step
}

/// A step as the files write it.
pub fn one(story: &Story, agent: &Agent, words: &[Word], written: &told::Step) -> Step {
    let line = written.line.as_str();
    let text = written.text.as_deref();
    let mut heard = words
        .iter()
        .filter(|word| word.who == agent.id && word.read == Some(written.at));
    let mut step = match written.kind {
        Kind::Think => Step::new(RunStepKind::Thought, "Thought about it."),
        Kind::Say => Step::new(RunStepKind::Said, "Said something."),
        Kind::Ask => Step::new(RunStepKind::Asked, line),
        Kind::Start => Step::new(RunStepKind::Delegated, line),
        Kind::Read => match (heard.next(), heard.next()) {
            (None, _) => Step::new(RunStepKind::Read, line),
            (Some(word), None) => Step {
                run: word.from.clone(),
                ..Step::new(RunStepKind::Told, line)
            },
            _ => Step::new(RunStepKind::Told, line),
        },
        Kind::Change | Kind::Picture | Kind::Open => Step::new(RunStepKind::Changed, line),
        Kind::Run | Kind::Search => Step::new(RunStepKind::Looked, line),
    };
    step.running = written.running;
    match written.kind {
        // Its own words, and the first of them say it in one line.
        Kind::Think | Kind::Say => {
            let more = text.map(|text| format!("\n\n{text}"));
            step.said = Some(format!("{line}{}", more.unwrap_or_default()));
        }
        Kind::Start => step.run = written.agent.clone(),
        Kind::Change if written.made.is_some() => letters(story, agent, written, &mut step),
        Kind::Change => {
            step.writes = text.map(changes).unwrap_or_default();
            step.path = step.writes.first().map(|change| change.path.clone());
        }
        Kind::Read => step.path = paths(line).next(),
        Kind::Search => step.path = text.and_then(|text| paths(text).next()),
        _ => {}
    }
    if step.said.is_none() && step.shows.is_none() {
        step.shows = text.map(str::to_owned);
    }

    let shown = written.picture.as_deref().and_then(|id| story.picture(id));
    if let Some(picture) = shown {
        let path = pictures::path_of(picture);
        if written.kind == Kind::Picture {
            step.makes = pictures::made_by(agent, written, picture);
            step.writes = vec![added(&path)];
        }
        step.path = step.path.or(Some(path));
    }
    step
}

/// Clove's letters are what it made, so they stand below the step that wrote them.
fn letters(story: &Story, agent: &Agent, written: &told::Step, step: &mut Step) {
    let all = agent.made.iter().flat_map(|made| &made.items).zip(1..);
    let first = written.text.iter().flat_map(|text| paths(text)).count() > 1;
    let mut shows = Vec::new();
    for (letter, n) in all.filter(|(_, n)| first || *n == 3) {
        let path = format!("letters/{n}.md");
        let text = match n {
            3 if first => &story.added.third_letter_before,
            _ => &letter.text,
        };
        shows.push(format!("{path}\n{}\n{text}", letter.to));
        step.writes.push(added(&path));
    }
    step.path = step.writes.first().map(|change| change.path.clone());
    step.shows = Some(shows.join("\n\n"));
}

fn added(path: &str) -> RunChange {
    RunChange {
        path: path.into(),
        kind: RunChangeKind::Added,
    }
}

/// The files that a step says it wrote, line by line.
fn changes(text: &str) -> Vec<RunChange> {
    let lines = text.lines().filter_map(|line| {
        let there_before = line.contains("lines added");
        let kind = if there_before {
            RunChangeKind::Modified
        } else {
            RunChangeKind::Added
        };
        paths(line).next().map(|path| RunChange { path, kind })
    });
    lines.collect()
}

/// Words that name a file or a folder: "scene/hill.json:", "labels.svg", but not "3.4".
fn paths(text: &str) -> impl Iterator<Item = String> {
    let words = text.split_whitespace();
    let words = words.map(|word| word.trim_end_matches([':', ',', '.']));
    let named = words.filter(|word| {
        let ending = word.rsplit_once('.').map_or("", |(_, ending)| ending);
        let letters = ending.bytes().all(|byte| byte.is_ascii_alphabetic());
        word.contains('/') || (2..=5).contains(&ending.len()) && letters
    });
    named.map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_told_from_a_number_and_from_the_end_of_a_sentence() {
        let found = |text| paths(text).collect::<Vec<_>>();
        assert_eq!(
            found("scene/hill.json: cut as far as the middle."),
            ["scene/hill.json"]
        );
        assert_eq!(
            found("houses/house-09.png: 3.4 MB before, 2.2 MB now"),
            ["houses/house-09.png"]
        );
        assert_eq!(found("houses/: 14 new files"), ["houses/"]);
        assert_eq!(found("Read paper.md and looked at the quay"), ["paper.md"]);
        assert!(found("It took 2.1 seconds. Nothing else.").is_empty());
    }
}
