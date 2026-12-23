//! The small invented life AkashOS ships with, described in `docs/SAMPLE_WORLD.md`.
//!
//! Everyone and everything in it is fictional. It is written around the person's own
//! today and written again each day, so dates and weekdays in the text always agree.

mod mail;
mod metrics;
mod notes;
mod pictures;
#[cfg(test)]
mod tests;
mod things;
mod today;

pub(crate) use today::Today;

use akash_proto::{Email, Importance, Item, ItemBody, ItemId, Link, Person, Relation};

pub(crate) fn world(today: &Today) -> Vec<Item> {
    let mut items = mail::all(today);
    items.extend(metrics::all(today));
    items.extend(pictures::all(today));
    items.extend(things::todos(today));
    items.extend(things::files(today));
    items.extend(notes::all(today));
    items.extend(things::events(today));
    items.into_iter().map(|draft| draft.0).collect()
}

/// The Thursday you first saw Kura Hall, in days from today. Kamakura was the weekend
/// after it.
fn visit(today: &Today) -> i64 {
    today.last(today::THURSDAY, -40)
}

/// A sample item being written.
struct Draft(Item);

impl Draft {
    fn new(id: &str, title: &str, created_ms: i64, body: ItemBody) -> Self {
        Self(Item {
            id: id.into(),
            title: title.into(),
            created_ms,
            updated_ms: created_ms,
            tags: Vec::new(),
            links: Vec::new(),
            sample: true,
            body,
        })
    }

    fn updated(mut self, at_ms: i64) -> Self {
        self.0.updated_ms = at_ms;
        self
    }

    fn tags(mut self, tags: &[&str]) -> Self {
        self.0.tags = tags.iter().map(|tag| (*tag).into()).collect();
        self
    }

    fn link(mut self, relation: Relation, to: &[&str]) -> Self {
        let links = to.iter().map(|to| Link {
            to: ItemId::from(*to),
            relation,
        });
        self.0.links.extend(links);
        self
    }

    fn about(self, to: &[&str]) -> Self {
        self.link(Relation::About, to)
    }

    fn mentions(self, to: &[&str]) -> Self {
        self.link(Relation::Mentions, to)
    }

    fn attaches(self, to: &[&str]) -> Self {
        self.link(Relation::Attachment, to)
    }

    fn part_of(self, to: &str) -> Self {
        self.link(Relation::PartOf, &[to])
    }

    fn follows(self, to: &str) -> Self {
        self.link(Relation::FollowsUp, &[to])
    }

    fn email(mut self, change: impl FnOnce(&mut Email)) -> Self {
        if let ItemBody::Email(email) = &mut self.0.body {
            change(email);
        }
        self
    }

    fn unread(self) -> Self {
        self.email(|email| email.unread = true)
    }

    fn rank(mut self, importance: Importance) -> Self {
        match &mut self.0.body {
            ItemBody::Email(email) => email.importance = importance,
            ItemBody::Todo(todo) => todo.priority = importance,
            _ => {}
        }
        self
    }

    fn matters_now(self) -> Self {
        self.rank(Importance::High)
    }

    fn quiet(self) -> Self {
        self.rank(Importance::Low)
    }

    fn needs_reply(self) -> Self {
        self.email(|email| email.needs_reply = true)
    }

    fn thread(self, name: &str) -> Self {
        self.email(|email| email.thread = Some(name.into()))
    }
}

fn person(name: &str, address: &str, role: &str) -> Person {
    Person {
        name: name.into(),
        address: Some(address.into()),
        role: Some(role.into()),
    }
}

fn you() -> Person {
    Person {
        name: "You".into(),
        address: Some("you@smallhours.example".into()),
        role: None,
    }
}

fn noor() -> Person {
    person("Noor Haddad", "noor@smallhours.example", "Co-founder")
}

fn kenji() -> Person {
    person("Kenji Mori", "kenji@kurahall.example", "Kura Hall, Tokyo")
}

fn theo() -> Person {
    person(
        "Theo Lindqvist",
        "theo@lindqvist.example",
        "Lamp electronics",
    )
}

fn ines() -> Person {
    person("Ines Duarte", "ines@duarte.example", "Photographer")
}

fn saoirse() -> Person {
    person(
        "Saoirse Quinn",
        "saoirse@slowobjects.example",
        "Editor, Slow Objects",
    )
}

fn priya() -> Person {
    person(
        "Priya Raman",
        "priya@raman.example",
        "Advisor and first investor",
    )
}

fn dad() -> Person {
    person("Dad", "dad@family.example", "Family")
}

/// Joins text that was wrapped to fit the source. A blank line still starts a new
/// paragraph, and a list line still starts a new line.
fn prose(text: &str) -> String {
    let mut out = String::new();
    let mut paragraph_ended = false;
    for line in text.trim().lines().map(str::trim) {
        if line.is_empty() {
            paragraph_ended = true;
            continue;
        }
        let numbered = line
            .split_once(". ")
            .is_some_and(|(n, _)| n.parse::<u8>().is_ok());
        if paragraph_ended {
            out.push_str("\n\n");
        } else if line.starts_with("- ") || numbered {
            out.push('\n');
        } else if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(line);
        paragraph_ended = false;
    }
    out
}
