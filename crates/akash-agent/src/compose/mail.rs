//! What mail says: who wants what, and by when.

use akash_cards::plain_text;
use akash_proto::{Email, Importance, Item, ItemBody, ItemKind};

use super::{
    plans::gives_a_time,
    say::Said,
    text::{count, list, shorten, stopped, uncapital, verb},
};
use crate::{
    gather::{Answer, Group, facts::split},
    intent::{
        Asks, Clause, SAYING, State,
        lexicon::lexicon,
        words::{self, stem},
    },
};

/// More than any sentence.
const LONGEST: usize = 1000;

impl Answer {
    /// What a letter says, and always as theirs: "Kenji needs the headcount by tomorrow
    /// evening", "Tern Freight: Flying the 40 lamps would cost $1,870".
    pub(super) fn gist(&self, m: &Email) -> String {
        // A sentence with an address in it is not repeated here.
        let plain = split(&m.gist)
            .into_iter()
            .filter(|s| plain_text(s, LONGEST));
        let gist = plain.collect::<Vec<_>>().join(" ");
        if gist.is_empty() {
            let name = self.sender(m);
            return stopped(&format!(
                "{name} sent a message with a link or an address in it"
            ));
        }
        self.theirs(m, &shorten(&gist))
    }

    /// Puts whoever wrote these words in front of them. The words of a letter are never
    /// said as if AkashOS knew them to be true.
    fn theirs(&self, m: &Email, words: &str) -> String {
        let name = self.sender(m);
        let rest = words.strip_prefix(&name);
        let named = rest.is_some_and(|rest| !rest.starts_with(char::is_alphanumeric));
        // Anyone can call themselves "Your account" and write that your account is locked.
        let known = || {
            let who = self.world.who(&m.from, false);
            let first = words::read(&name).into_iter().next();
            who.is_some_and(|who| self.world.people[who].own)
                || first.is_some_and(|w| !lexicon().english(&w.text) && !lexicon().knows(&w.text))
        };
        if named && known() {
            return stopped(words);
        }
        if acts(words.split_whitespace().next().unwrap_or_default()) {
            return stopped(&format!("{name} {}", uncapital(words)));
        }
        stopped(&format!("{name}: {words}"))
    }

    /// The sentence of a gist that says what is wanted, on its own.
    pub(super) fn wanted(&self, m: &Email) -> String {
        let gist = self.gist(m);
        // "She needs three images" is the point of a letter that opens with good news.
        for sentence in split(&gist) {
            let mut words = sentence.split_whitespace();
            let (Some(who), Some(does)) = (words.next(), words.next()) else {
                continue;
            };
            let pronoun = matches!(who, "He" | "She" | "They");
            if pronoun && matches!(stem(does).as_str(), "need" | "want" | "ask") {
                let rest = sentence[who.len()..].trim_start();
                return format!("{} {rest}", self.sender(m));
            }
        }
        gist
    }

    pub(super) fn senders(&self, items: &[&Item]) -> Vec<String> {
        let mut names = vec![];
        for item in items {
            if let ItemBody::Email(m) = &item.body {
                let name = self.sender(m);
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        names
    }

    pub(super) fn emails(&self, group: &Group, items: &[&Item]) -> Said {
        let mail: Vec<&Email> = items
            .iter()
            .filter_map(|i| match &i.body {
                ItemBody::Email(m) => Some(m),
                _ => None,
            })
            .collect();
        let Some(lead) = mail.first().copied() else {
            return Said::default();
        };
        if mail.len() == 1 {
            return self.email(&group.clause, items[0], lead);
        }
        let clause = &group.clause;
        let n = mail.len();
        let point = self.gist(lead);
        let small = self.wanted(lead);
        let senders = self.senders(items);
        let from = list(&senders);
        let all = count(n, &self.sort_of(clause, &mail, &senders));
        let are = verb(senders.len(), "is", "are");

        if let Some(introduction) = self.introduction(clause, clause.who()) {
            return Said::new(introduction, point);
        }
        if clause.has(State::Reply) {
            let waiting = if self.intent.settled {
                Some(format!("No, {from} {are} still waiting"))
            } else if self.intent.yes_no {
                Some(format!("Yes, {from} {are} waiting for a reply"))
            } else if clause.asks(Asks::Who) {
                Some(format!("{from} {are} waiting for you"))
            } else {
                None
            };
            if let Some(waiting) = waiting {
                return Said::new(waiting, point);
            }
        }
        // A few names are worth giving. More would bury the number.
        let with_names = if senders.len() <= 3 && !all.contains(&from) {
            format!("{all}, from {from}")
        } else {
            all.clone()
        };
        if clause.asks(Asks::Who) {
            return Said::new(format!("{from} wrote"), format!("{all}. {point}"));
        }
        if clause.asks(Asks::HowMany) {
            return Said::new(with_names, point);
        }
        if self.exists() {
            return Said::new(format!("Yes, {with_names}"), point);
        }
        // One that is waiting, or matters more than the rest, speaks for all of them.
        let rank = |m: &Email| (m.needs_reply, m.importance == Importance::High && m.unread);
        if lead.needs_reply || rank(lead) != rank(mail[1]) {
            let most = if lead.needs_reply {
                "urgent"
            } else {
                "important"
            };
            let frame = format!("The most {most} of {all}");
            return Said::new(point, frame.clone()).headed(small, frame);
        }
        let latest = mail.iter().max_by_key(|m| m.sent_ms).copied();
        let latest = latest.unwrap_or(lead);
        // "On 14 December, the latest on 14 December" says it twice.
        let day = clause.when().filter(|w| w.back.0 == w.back.1);
        let last = match day {
            Some(_) => format!("at {}", self.day.time(latest.sent_ms)),
            None => self.moment(latest.sent_ms),
        };
        let point = format!("{all}, the latest {last}");
        let gist = self.gist(latest);
        Said::new(point, gist.clone()).headed(all, gist)
    }

    /// The noun for some mail, saying only what is true of all of it: "unread email*",
    /// "email* from Kenji yesterday".
    fn sort_of(&self, clause: &Clause, mail: &[&Email], senders: &[String]) -> String {
        let mut noun = String::new();
        if clause.has(State::Unread) {
            noun.push_str("unread ");
        }
        if clause.has(State::Important) {
            noun.push_str("important ");
        }
        noun.push_str("email*");
        if clause.who().is_some() || senders.len() <= 2 {
            noun.push_str(" from ");
            noun.push_str(&list(senders));
        }
        if let Some(when) = clause.when() {
            let from = if when.said.starts_with("more than") {
                " from "
            } else {
                " "
            };
            noun.push_str(from);
            noun.push_str(&when.said);
        }
        let plain = clause.kinds().all(|k| k == ItemKind::Email)
            && clause.states().next().is_none()
            && clause.when().is_none()
            && clause.who().is_none();
        let waiting = mail.iter().all(|m| m.needs_reply);
        if clause.has(State::Reply) || plain && waiting {
            noun.push_str(" waiting for a reply");
        }
        noun
    }

    /// Whether the question is if there is anything at all: "any word from Theo?" Only that
    /// is answered by there being a letter. "Was anyone charged twice?" is not.
    fn exists(&self) -> bool {
        let words = words::read(&self.request);
        let said = words.iter().any(|w| {
            SAYING.contains(&w.stem.as_str()) || matches!(w.stem.as_str(), "hear" | "touch")
        });
        self.any_at_all() || self.intent.yes_no && said
    }

    /// "Is there", "do we have", "any": a yes means that there is one.
    pub(super) fn any_at_all(&self) -> bool {
        let words = words::read(&self.request);
        let text = |i: usize| words.get(i).map_or("", |w| w.text.as_str());
        let some = (0..3).any(|i| text(i).starts_with("any") && text(i) != "anyone");
        let there = text(1) == "there";
        let have = matches!(text(1), "i" | "we") && matches!(text(2), "have" | "got" | "get");
        self.intent.yes_no && (some || there || have)
    }

    fn email(&self, clause: &Clause, item: &Item, m: &Email) -> Said {
        let name = self.sender(m);
        let sent = self.moment(m.sent_ms);
        let gist = self.gist(m);
        let small = self.wanted(m);
        let wrote = if m.needs_reply {
            format!("{name} wrote {sent} and is waiting for a reply")
        } else {
            format!("{name} wrote {sent}")
        };
        if let Some(quantity) = self.quantity_in(clause, item) {
            return Said::new(self.theirs(m, &quantity), wrote);
        }
        let fact = self.fact(clause, item);
        let fact = fact.map(|fact| self.theirs(m, &fact));
        if clause.asks(Asks::When) {
            // "What time does the door shut" is not about when that was written.
            return match fact.filter(|fact| gives_a_time(fact)) {
                Some(fact) => Said::new(fact, wrote),
                None => Said::new(wrote, gist),
            };
        }
        // "Who offered to help" is whoever wrote it. "Who bought one" may not be.
        let says = clause
            .leans
            .iter()
            .any(|(kind, _)| *kind == ItemKind::Email);
        let bare = clause.topics().next().is_none();
        let who = clause
            .who()
            .or_else(|| self.person().filter(|_| says || bare));
        if let Some(introduction) = self.introduction(clause, who) {
            return Said::new(introduction, gist);
        }
        if self.exists() {
            return Said::new(format!("Yes, {wrote}"), gist);
        }
        if let Some(fact) = fact {
            return Said::new(fact, wrote);
        }
        Said::new(gist, wrote.clone()).headed(small, wrote)
    }
}

/// Whether a gist opens with what the sender does: "Needs the headcount".
fn acts(word: &str) -> bool {
    const ACTS: &str = "needs wants asks offers loves loved says tells sends sent shares shared
        confirms confirmed agrees agreed found invites invited reminds suggests proposes reports
        answers promises apologises wonders hopes writes wrote likes thinks replied";
    let word = word.to_lowercase();
    ACTS.split_whitespace().any(|act| act == word)
}
