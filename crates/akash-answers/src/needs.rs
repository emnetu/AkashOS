//! "What needs me?" Everything that can need somebody stands in one list, whoever it is from,
//! and what can wait the least comes first.

use akash_proto::{
    Deed, FieldName, Importance, Item, ItemBody, ItemKind, MAX_ROWS, Mark, Mention, Part, Record,
    RecordKind, RunState, Shows, Value,
};

use crate::{
    Answer, Clock, Worked,
    agents::Stands,
    cut, name,
    words::{capital, counted, number},
};

const HOUR: i64 = 3_600_000;

/// Why it needs somebody, and with that how long it can wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Waits {
    /// It begins or is due within the hour.
    Soon,
    /// An agent can't go on.
    Asks,
    /// An agent has ended, one way or another.
    Ended,
    Late,
    Today,
    Reply,
}

struct Need {
    waits: Waits,
    /// Practice comes after all that is real and just as urgent, then by this.
    order: (bool, i64),
    /// "Kite waits for your answer", and the words of it that lead there.
    says: String,
    leads: String,
    record: Record,
}

/// `known` are all agents, `items` what the person has that could need them today: mail that
/// waits for a reply, tasks and appointments. With `who` it is only about somebody who waits.
pub fn needs(known: &[Worked], items: &[Item], who: bool, clock: Clock) -> Answer {
    let own = items.iter().enumerate();
    let own = own.filter(|(_, item)| !who || item.kind() == ItemKind::Email);
    let own = own.filter_map(|(at, item)| own_need(at, item, clock));
    let mut all: Vec<Need> = known.iter().filter_map(agent).chain(own).collect();
    all.sort_by_key(|need| (need.waits, need.order));

    let from = from(known, items, who);
    let next = ["What are the agents doing?", "Where did I stop?"];
    let Some(first) = all.first() else {
        let at_work = known.iter().filter(|worked| !worked.is_practice());
        let at_work = at_work.filter(|worked| worked.stands() == Stands::Works);
        let nothing = match who {
            true => "Nobody is waiting for you right now.",
            false => "Nothing needs you right now.",
        };
        let says = match at_work.count() {
            0 => nothing.into(),
            1 => format!("{nothing} One agent is at work."),
            n => format!("{nothing} {} agents are at work.", capital(number(n))),
        };
        return Answer::new(says, from, clock).then(&next);
    };
    let more = match all.len() - 1 {
        0 => String::new(),
        1 if who => ", and one more needs you".into(),
        n if who => format!(", and {} more need you", number(n)),
        1 => ", and one more thing needs you".into(),
        n => format!(", and {} more things need you", number(n)),
    };
    let mut answer = Answer::new(format!("{}{more}.", first.says), from, clock).then(&next);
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

fn from(known: &[Worked], items: &[Item], who: bool) -> String {
    let samples = items.iter().filter(|item| item.sample).count();
    let own = match samples {
        0 if who => "your mail",
        _ if who => "sample mail",
        0 => "your mail, tasks and calendar",
        n if n < items.len() => "your mail, tasks and calendar, some of it sample data",
        _ => "sample mail, tasks and plans",
    };
    match known.len() {
        0 => own.into(),
        n => format!("{} and {own}", counted(n, "agent")),
    }
}

fn agent(worked: &Worked) -> Option<Need> {
    let run = &worked.run;
    let mut record = worked.record();
    let who = record.name.clone();
    let (waits, does) = match worked.stands() {
        Stands::Asks => (Waits::Asks, "waits for your answer"),
        Stands::Changed => (Waits::Ended, "is ready for your review"),
        Stands::Answered if !run.seen => (Waits::Ended, "has answered you"),
        Stands::Failed if !run.seen => (Waits::Ended, "failed"),
        Stands::Stopped if run.cut_off && !run.seen => {
            let did = Value::Words("Stopped when AkashOS restarted".into());
            record = record.with(FieldName::Did, did);
            (Waits::Ended, "stopped when AkashOS restarted")
        }
        _ => return None,
    };
    if run.state == RunState::NeedsYou
        && let Some(question) = &run.question
    {
        // What it wants to know says more than what it was told to do.
        let asks = format!("{}…{}", question.before.0, question.after.0);
        let asks = Value::Said {
            text: cut(&asks),
            by: None,
        };
        record = record.with(FieldName::Task, asks);
    }
    Some(Need {
        waits,
        order: (worked.is_practice(), run.since_ms),
        says: format!("{who} {does}"),
        leads: who,
        record,
    })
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
            let leads = "One of your tasks".to_owned();
            let says = format!("{leads} is {does}");
            (waits, due, "Your task".into(), capital(does), says, leads)
        }
        ItemBody::Event(event) if event.end_ms > clock.now_ms && today(event.start_ms) => {
            let start = event.start_ms;
            if !soon(start) {
                return None;
            }
            let time = clock.time(start);
            let does = match start <= clock.now_ms {
                true => format!("began at {time}"),
                false => format!("begins at {time}"),
            };
            let leads = "Something in your calendar".to_owned();
            let says = format!("{leads} {does}");
            (
                Waits::Soon,
                start,
                "Your calendar".into(),
                capital(does),
                says,
                leads,
            )
        }
        _ => return None,
    };
    let title = Value::Said {
        text: cut(&item.title),
        by: None,
    };
    let record = Record::new(format!("item-{}", item.id.0), RecordKind::Item, who)
        .with(FieldName::Task, title)
        .with(FieldName::State, Value::State(Mark::You))
        .with(FieldName::Did, Value::Words(does))
        .opens(Deed::ShowItem {
            id: item.id.clone(),
        });
    Some(Need {
        waits,
        order: (false, order),
        says,
        leads,
        record,
    })
}
