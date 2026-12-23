//! Mail. A letter keeps what was written apart from what is said about it, a digest is
//! slips laid out by weight, and an inbox is set like the credits of a film.

use akash_proto::{Card, DrillTarget, Email, Item, ItemBody};
use leptos::prelude::*;

use super::{
    Around, Desk, Drill, Ground, Turned, beside,
    format::{sentences, typeset},
};

const REPLY: &str = "Needs a reply. ";

pub fn draw(card: Card, around: &Around) -> impl IntoView + use<> {
    let mail: Vec<_> = card
        .items
        .into_iter()
        .filter_map(|item| match &item.body {
            ItemBody::Email(mail) => Some((mail.clone(), item)),
            _ => None,
        })
        .collect();
    match card.variant.as_str() {
        "inbox" => inbox(mail).into_any(),
        "digest" => digest(mail, &around.heard).into_any(),
        _ => {
            let mail = mail.into_iter().next();
            mail.map(|mail| letter(mail, &around.heard)).into_any()
        }
    }
}

fn open(item: &Item) -> DrillTarget {
    DrillTarget::Item {
        id: item.id.clone(),
    }
}

/// Anybody can write under any name, so the address stands beside it, and in full: the end
/// is the part that gives a stranger away.
fn address(mail: &Email) -> impl IntoView + use<> {
    let address = mail.from.address.clone();
    address.map(|address| view! { <span class="small quiet address">{address}</span> })
}

/// Whether the view has said it already, right above.
pub(crate) fn is_heard(gist: &str, heard: &str) -> bool {
    heard.contains(typeset(gist).trim_end_matches('.'))
}

fn unread(desk: Desk, item: Item) -> impl Fn() -> bool + Copy + Send + Sync {
    let item = StoredValue::new(item);
    move || item.with_value(|item| matches!(desk.now(item).body, ItemBody::Email(m) if m.unread))
}

/// Their own words: past the hello, and past whatever the gist has already told you.
fn pulled(text: &str, gist: &str) -> String {
    let passage = text
        .split("\n\n")
        .map(str::trim)
        .find(|p| p.chars().count() > 40)
        .unwrap_or_else(|| text.trim());
    let told = weighty(gist);
    let mut rest = passage;
    while let Some(end) = rest.find(['.', '?', '!']).map(|at| at + 1) {
        let (sentence, after) = rest.split_at(end);
        let words = weighty(sentence);
        let again = words.iter().filter(|word| told.contains(word)).count();
        if after.trim().is_empty() || again == 0 || again * 2 < words.len() {
            break;
        }
        rest = after.trim_start();
    }
    let whole = sentences(rest, 260);
    typeset(if whole.is_empty() { rest } else { whole })
}

fn weighty(sentence: &str) -> Vec<String> {
    sentence
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.len() > 4)
        .map(str::to_lowercase)
        .collect()
}

/// `heard` is what the view has already said about it.
fn letter((mail, item): (Email, Item), heard: &str) -> impl IntoView + use<> {
    let desk = Desk::expect();
    let gist = (!is_heard(&mail.gist, heard)).then(|| typeset(&mail.gist));
    let sent = mail.sent_ms;
    let when = move || {
        let clock = desk.clock.get();
        format!("{}, {}", clock.day(sent), clock.time(sent))
    };
    let around = beside(&item);
    view! {
        <div
            class="sheet letter"
            data-testid="item"
            data-item-id=item.id.0
            data-call=mail.needs_reply.to_string()
        >
            <Ground />
            {mail.needs_reply.then(|| view! { <Turned why="" /> })}
            <div class="margin">
                <p class="name">{mail.from.name.clone()}</p>
                {address(&mail)}
                <p class="small quiet">{mail.from.role}</p>
                <p class="small quiet">{when}</p>
                {mail.needs_reply.then(|| view! { <p class="small waits">"Waiting for a reply"</p> })}
                {gist.map(|gist| view! { <p class="gist">{gist}</p> })}
                {around}
            </div>
            <div class="letter-body">
                <h3 class="say" data-size="head">
                    {typeset(&item.title)}
                </h3>
                <div class="written">
                    {mail
                        .text
                        .split("\n\n")
                        .map(|p| view! { <p>{typeset(p.trim())}</p> })
                        .collect_view()}
                </div>
            </div>
        </div>
    }
}

/// One message of a digest. What the view has said about it gives way to its own words.
pub(crate) struct Slip {
    pub lead: bool,
    pub mail: Email,
    pub item: Item,
    pub gist: Option<String>,
    pub words: Option<String>,
}

impl Slip {
    pub fn new(place: usize, count: usize, (mail, item): (Email, Item), heard: &str) -> Self {
        let gist = (!is_heard(&mail.gist, heard)).then(|| typeset(&mail.gist));
        let speaks = place == 0 || count == 2 || gist.is_none();
        Self {
            lead: place == 0,
            words: speaks.then(|| pulled(&mail.text, &mail.gist)),
            mail,
            item,
            gist,
        }
    }

    /// About how tall it gets, in rem.
    pub fn tall(&self) -> f32 {
        let (wide, large) = if self.lead {
            (44.0, 40.0)
        } else {
            (31.0, 38.0)
        };
        let lines = |text: &Option<String>, wide: f32| {
            let text = text.as_deref().unwrap_or_default();
            (text.chars().count() as f32 / wide).ceil()
        };
        let apart = f32::from(self.gist.is_some() && self.words.is_some());
        3.6 + lines(&self.gist, wide) * 1.6 + (apart + lines(&self.words, large)) * 1.8
    }
}

fn digest(mail: Vec<(Email, Item)>, heard: &str) -> impl IntoView + use<> {
    let desk = Desk::expect();
    let count = mail.len();
    let mut mail: Vec<_> = mail
        .into_iter()
        .enumerate()
        .map(|(place, mail)| Slip::new(place, count, mail, heard))
        .collect();
    let tall: Vec<f32> = mail.iter().map(Slip::tall).collect();
    let beside = mail.split_off(level(&tall));
    view! {
        <ol class="slips" data-count=count.to_string()>
            {[mail, beside]
                .into_iter()
                .filter(|slips| !slips.is_empty())
                .map(|slips| {
                    view! {
                        <div role="presentation">
                            {slips.into_iter().map(|one| slip(desk, one)).collect_view()}
                        </div>
                    }
                })
                .collect_view()}
        </ol>
    }
}

/// How many of the slips go in the first of two columns, for both to end up as tall.
pub(crate) fn level(tall: &[f32]) -> usize {
    let all: f32 = tall.iter().sum();
    let mut so_far = 0.0;
    let gaps = tall.iter().map(|one| {
        so_far += one;
        (2.0 * so_far - all).abs()
    });
    let gaps = gaps.enumerate().min_by(|(_, a), (_, b)| a.total_cmp(b));
    gaps.map_or(0, |(at, _)| at + 1)
}

fn slip(desk: Desk, slip: Slip) -> impl IntoView {
    let Slip {
        lead,
        mail,
        item,
        gist,
        words,
    } = slip;
    let sent = mail.sent_ms;
    let address = address(&mail);
    view! {
        <li
            class="sheet slip"
            data-testid="item"
            data-item-id=item.id.0.clone()
            data-call=mail.needs_reply.to_string()
            data-lead=lead.to_string()
        >
            <Ground />
            <Drill class="slip-open" to=open(&item)>
                {mail.needs_reply.then(|| view! { <Turned why=REPLY /> })}
                <span class="slip-from small">
                    <b>{mail.from.name.clone()}</b>
                    {address}
                    <time class="quiet">{move || desk.clock.get().stamp(sent)}</time>
                </span>
                {gist.map(|gist| view! { <span class="gist">{gist}</span> })}
                {words.map(|words| view! { <span class="written pulled">{words}</span> })}
            </Drill>
        </li>
    }
}

fn inbox(mail: Vec<(Email, Item)>) -> impl IntoView {
    let desk = Desk::expect();
    let long = mail.len() > 14;
    let clock = desk.clock.get_untracked();
    let shared = shared_names(&mail);
    let mut days: Vec<(String, Vec<(Email, Item)>)> = Vec::new();
    for entry in mail {
        let day = clock.day(entry.0.sent_ms);
        match days.last_mut() {
            Some((name, list)) if *name == day => list.push(entry),
            _ => days.push((day, vec![entry])),
        }
    }
    view! {
        <div class="sheet credits" data-long=long.to_string()>
            <Ground />
            {days
                .into_iter()
                .map(|(day, list)| {
                    view! {
                        <section>
                            <h3 class="small quiet">{day}</h3>
                            <ol>
                                {list.into_iter().map(|entry| credit(desk, entry, &shared)).collect_view()}
                            </ol>
                        </section>
                    }
                })
                .collect_view()}
        </div>
    }
}

/// Names that more than one address writes under.
fn shared_names(mail: &[(Email, Item)]) -> Vec<String> {
    let senders = || mail.iter().map(|(mail, _)| &mail.from);
    let shared = senders().filter(|one| {
        senders().any(|other| one.name == other.name && one.address != other.address)
    });
    shared.map(|one| one.name.clone()).collect()
}

fn credit(desk: Desk, (mail, item): (Email, Item), shared: &[String]) -> impl IntoView + use<> {
    let unclear = shared.contains(&mail.from.name).then(|| address(&mail));
    let sent = mail.sent_ms;
    let unread = unread(desk, item.clone());
    view! {
        <li
            data-testid="item"
            data-item-id=item.id.0.clone()
            data-unread=move || unread().to_string()
            data-call=mail.needs_reply.to_string()
        >
            <Drill class="credit" to=open(&item)>
                <span class="credit-name">
                    {mail.from.name.clone()} {unclear}
                </span>
                <span class="credit-mark">
                    {mail.needs_reply.then(|| view! { <Turned why=REPLY /> })}
                </span>
                <span class="credit-gist">
                    {move || unread().then(|| view! { <span class="unseen">"Unread. "</span> })}
                    {typeset(&mail.gist)}
                </span>
                <time>{move || desk.clock.get().time(sent)}</time>
            </Drill>
        </li>
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn two_columns_end_up_as_tall() {
        for (tall, first) in [
            (&[9.0, 4.0, 4.0][..], 1),
            (&[5.0, 4.0, 4.0, 4.0, 4.0], 2),
            (&[14.0, 4.0, 4.0, 4.0, 4.0], 1),
            (&[6.0], 1),
            (&[], 0),
        ] {
            assert_eq!(super::level(tall), first, "{tall:?}");
        }
    }

    #[test]
    fn a_pulled_passage_skips_the_hello_and_what_the_gist_said() {
        let text = "Hi,\n\nCould you send me a final number by tomorrow evening? \
            Otherwise I have to let it go.";
        assert_eq!(
            super::pulled(text, "Kenji needs the final headcount by tomorrow evening."),
            "Otherwise I have to let it go."
        );
        assert_eq!(
            super::pulled("Friday is fine.", "Friday is fine."),
            "Friday is fine."
        );
    }
}
