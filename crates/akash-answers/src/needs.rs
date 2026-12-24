//! "What needs me?" Everything that can need somebody stands in one list, whoever it is from,
//! and what can wait the least comes first.

use akash_proto::{
    self as proto, Deed, FieldName, Importance, Item, ItemBody, ItemKind, MAX_ROWS, Mark, Mention,
    NeedFrom, Part, Record, RecordKind, Shows, Value,
};

use crate::{
    Answer, Clock, Worked,
    agents::Stands,
    cut, name,
    words::{capital, counted, number},
};

const HOUR: i64 = 3_600_000;
/// Whoever isn't there by then knows about it, or isn't coming.
const LATE: i64 = 15 * 60_000;

/// Why it needs somebody, and with that how long it can wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Waits {
    /// It begins or is due within the hour.
    Soon,
    /// An agent, a pull request or AkashOS itself waits for somebody. Among these the order is
    /// the one that the whole window has.
    Asked,
    Late,
    Today,
    Reply,
}

struct Need {
    waits: Waits,
    order: i64,
    /// "Kite waits for your answer", and the words of it that lead there.
    says: String,
    leads: String,
    record: Record,
}

/// `asked` is what the places say they need, `known` are all agents, and `items` what the person
/// has that could need them today: mail that waits for a reply, tasks and appointments. With
/// `who` it is only about somebody who waits. The examples belong to the world without
/// project grants. Practice questions in a real project still need an answer.
pub fn needs(
    asked: &[proto::Need],
    known: &[Worked],
    items: &[Item],
    projects: usize,
    who: bool,
    clock: Clock,
) -> Answer {
    let items: Vec<_> = items
        .iter()
        .filter(|item| projects == 0 || !item.sample)
        .filter(|item| !who || item.kind() == ItemKind::Email)
        .collect();
    let own = items
        .iter()
        .enumerate()
        .filter_map(|(at, item)| own_need(at, item, clock));
    let mut ordered: Vec<_> = asked.iter().collect();
    ordered.sort_by_key(|need| need.urgency());
    let agents = ordered
        .into_iter()
        .enumerate()
        .map(|(at, need)| agent(at, need, known, clock));
    let mut all: Vec<Need> = agents.chain(own).collect();
    all.sort_by_key(|need| (need.waits, need.order));

    let samples = items.iter().filter(|item| item.sample).count();
    let prefix = match samples {
        0 => "",
        n if n == items.len() && asked.is_empty() => "Sample data · ",
        _ => "Includes sample data · ",
    };
    let scope = match (projects > 0, who) {
        (true, _) if items.is_empty() => "your projects",
        (true, true) => "your projects and mail",
        (true, false) => "your projects, mail, tasks and calendar",
        (false, _) if samples > 0 && samples < items.len() => "personal and sample items",
        (false, true) if samples > 0 => "sample mail",
        (false, false) if samples > 0 => "sample mail, tasks and plans",
        (false, true) => "your mail",
        (false, false) => "your mail, tasks and calendar",
    };
    let from = match known.len() {
        0 => scope.to_owned(),
        n => format!("{} and {scope}", counted(n, "agent")),
    };
    let next = ["What are the agents doing?", "Where did I stop?"];
    let Some(first) = all.first() else {
        let at_work = known.iter().filter(|worked| !worked.is_practice());
        let at_work = at_work.filter(|worked| worked.stands() == Stands::Works);
        let nothing = match who {
            true => format!("{prefix}Nobody in {scope} is waiting for you right now."),
            false => format!("{prefix}Nothing in {scope} needs you right now."),
        };
        let says = match at_work.count() {
            0 => nothing,
            1 => format!("{nothing} One agent is at work."),
            n => format!("{nothing} {} agents are at work.", capital(number(n))),
        };
        let mut answer = Answer::new(says, from, clock).then(&next);
        answer.evidence.no_needs = true;
        return answer;
    };
    let more = match all.len() - 1 {
        0 => String::new(),
        1 if who => ", and one more needs you".into(),
        n if who => format!(", and {} more need you", number(n)),
        1 => ", and one more thing needs you".into(),
        n => format!(", and {} more things need you", number(n)),
    };
    let mut answer = Answer::new(format!("{prefix}{}{more}.", first.says), from, clock).then(&next);
    answer.evidence.mentions = vec![Mention {
        words: first.leads.clone(),
        record: first.record.id.clone(),
    }];
    all.truncate(MAX_ROWS);
    answer.evidence.records = all.into_iter().map(|need| need.record).collect();
    let rows = answer.evidence.records.iter();
    answer.evidence.parts = vec![Part {
        shows: Shows::Table,
        says: None,
        rows: rows.map(|record| record.id.clone()).collect(),
        fields: vec![FieldName::Task, FieldName::Did],
    }];
    answer
}

/// `at` is its place in the order of the window. One question can hold up several agents, and
/// then it is still one.
fn agent(at: usize, need: &proto::Need, known: &[Worked], clock: Clock) -> Need {
    let worked = match &need.from {
        NeedFrom::Run { run } => known.iter().find(|worked| worked.run.run_id == *run),
        _ => None,
    };
    let mut record = match worked {
        Some(worked) => worked.record(),
        // Its own sentence says it all.
        None => {
            let who = match &need.from {
                NeedFrom::Run { .. } => "An agent".into(),
                NeedFrom::Terminal { .. } => "A terminal".into(),
                NeedFrom::PullRequest { number, .. } => format!("Pull request {number}"),
                NeedFrom::AkashOs => "AkashOS".into(),
            };
            let kind = match need.from {
                NeedFrom::Run { .. } => RecordKind::Run,
                _ => RecordKind::Item,
            };
            let asks = cut(need.asks.trim_end_matches('.'));
            // Its title is somebody else's, so it stands apart from our sentence. The number is
            // in the name of the row already.
            let (about, did) = match &need.from {
                NeedFrom::PullRequest { title, number, .. } => {
                    let text = cut(&title.0);
                    let did = asks.strip_prefix(&format!("{number} "));
                    let did = did.map(|did| capital(did.into())).unwrap_or(asks);
                    (Value::Said { text, by: None }, did)
                }
                _ => (Value::Words(asks), "Needs you".into()),
            };
            let record = Record::new(format!("need-{at}"), kind, who)
                .with(FieldName::Task, about)
                .with(FieldName::State, Value::State(Mark::You))
                .with(FieldName::Did, Value::Words(did));
            match &need.from {
                NeedFrom::Run { run } => record.opens(Deed::ReviewRun { run: run.clone() }),
                NeedFrom::Terminal { session } => record.opens(Deed::ShowTerminal {
                    session: session.clone(),
                }),
                NeedFrom::PullRequest {
                    project, number, ..
                } => record.opens(Deed::ShowPulls {
                    project: Some(project.clone()),
                    number: Some(*number),
                }),
                NeedFrom::AkashOs => record,
            }
        }
    };
    if let (NeedFrom::Run { .. }, [_, others @ ..]) = (&need.from, &need.holds_up[..])
        && !others.is_empty()
    {
        record.name = match others {
            [other] => format!("{} and {}", record.name, name(other, "another")),
            _ => format!("{} and {} others", record.name, number(others.len())),
        };
    }
    let question = worked.and_then(|worked| worked.run.question.as_ref());
    let asks = worked.is_none_or(|worked| worked.stands() == Stands::Asks);
    if let Some(question) = question.filter(|_| asks) {
        // What it wants to know says more than what it was told to do.
        let asks = format!("{}…{}", question.before.0, question.after.0);
        let asks = Value::Said {
            text: cut(&asks),
            by: None,
        };
        record = record.with(FieldName::Task, asks);
    }
    let does = match worked.map(Worked::stands) {
        Some(Stands::Asks) if need.holds_up.len() > 1 => "wait for your answer",
        Some(Stands::Asks) => "waits for your answer",
        Some(Stands::Changed) => "is ready for your review",
        Some(Stands::Answered) => "has answered you",
        _ if need.is_finished_work() => "waits for your yes",
        _ => "needs you",
    };
    let (waits, order) = match need.by_ms {
        Some(by) if by - clock.now_ms <= HOUR => (Waits::Soon, by),
        _ => (Waits::Asked, at as i64),
    };
    let who = record.name.clone();
    let says = match &need.from {
        NeedFrom::PullRequest { number, .. } if need.asks.starts_with(&format!("{number} ")) => {
            let first = need.asks.split(". ").next().unwrap_or_default();
            format!("Pull request {}", cut(first.trim_end_matches('.')))
        }
        _ => format!("{who} {does}"),
    };
    Need {
        waits,
        order,
        says,
        leads: who,
        record,
    }
}

/// `at` is where it stands among the others, and they come with the most important first.
fn own_need(at: usize, item: &Item, clock: Clock) -> Option<Need> {
    let soon = |ms: i64| ms - clock.now_ms <= HOUR;
    let today = |ms: i64| clock.days_away(ms) == 0;
    let (waits, order, who, does, says, leads) = match &item.body {
        ItemBody::Email(mail) if mail.needs_reply => {
            let who = name(&mail.from.name, "Somebody");
            let first = i64::from(mail.importance != Importance::High);
            let does = "Waits for your reply".to_owned();
            let says = format!("{who} waits for your reply");
            let order = first * 1_000_000 + at as i64;
            (Waits::Reply, order, who.clone(), does, says, who)
        }
        ItemBody::Todo(task) if !task.done => {
            let due = task.due_ms?;
            let (waits, does) = match clock.days_away(due) {
                -1 => (Waits::Late, "one day late".into()),
                days if days < 0 => (
                    Waits::Late,
                    format!("{} days late", number(days.unsigned_abs() as usize)),
                ),
                0 if due < clock.now_ms => (Waits::Late, format!("due since {}", clock.time(due))),
                0 if clock.time(due) == "23:59" => (Waits::Today, "due today".into()),
                0 if soon(due) => (Waits::Soon, format!("due at {}", clock.time(due))),
                0 => (Waits::Today, format!("due today at {}", clock.time(due))),
                _ => return None,
            };
            let (leads, label) = if item.sample {
                ("A task", "Sample task")
            } else {
                ("One of your tasks", "Your task")
            };
            let says = format!("{leads} is {does}");
            (waits, due, label.into(), capital(does), says, leads.into())
        }
        ItemBody::Event(event) if event.end_ms > clock.now_ms && today(event.start_ms) => {
            let start = event.start_ms;
            let goes_on = clock.now_ms - start > LATE;
            if !soon(start) || goes_on || clock.takes_whole_days(start, event.end_ms) {
                return None;
            }
            let time = clock.time(start);
            let does = match start <= clock.now_ms {
                true => format!("began at {time}"),
                false => format!("begins at {time}"),
            };
            let (leads, label) = if item.sample {
                ("An event", "Sample calendar")
            } else {
                ("Something in your calendar", "Your calendar")
            };
            let says = format!("{leads} {does}");
            (
                Waits::Soon,
                start,
                label.into(),
                capital(does),
                says,
                leads.into(),
            )
        }
        _ => return None,
    };
    let title = Value::Said {
        text: cut(&item.title),
        by: None,
    };
    // If everything stood out, nothing would.
    let mark = match waits {
        Waits::Soon | Waits::Late => Mark::You,
        _ => Mark::Next,
    };
    let record = Record::new(format!("item-{}", item.id.0), RecordKind::Item, who)
        .with(FieldName::Task, title)
        .with(FieldName::State, Value::State(mark))
        .with(FieldName::Did, Value::Words(does))
        .opens(Deed::ShowItem {
            id: item.id.clone(),
        });
    Some(Need {
        waits,
        order,
        says,
        leads,
        record,
    })
}
