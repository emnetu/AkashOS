//! Mail. A letter keeps what was written apart from what is said about it, a digest is
//! slips laid out by weight, and an inbox is set like the credits of a film.

use akash_proto::{Card, DrillTarget, Email, Item, ItemBody};
use leptos::prelude::*;

use super::{
    Desk, Drill, Ground, Turned,
    format::{beside_name, typeset},
};

const REPLY: &str = "Needs a reply. ";

pub fn draw(card: Card) -> impl IntoView {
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
        "digest" => digest(mail).into_any(),
        _ => mail.into_iter().next().map(letter).into_any(),
    }
}

fn open(item: &Item) -> DrillTarget {
    DrillTarget::Item {
        id: item.id.clone(),
    }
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
    typeset(rest)
}

fn weighty(sentence: &str) -> Vec<String> {
    sentence
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.len() > 3)
        .map(str::to_lowercase)
        .collect()
}

fn letter((mail, item): (Email, Item)) -> impl IntoView {
    let desk = Desk::expect();
    let sent = mail.sent_ms;
    let when = move || {
        let clock = desk.clock.get();
        format!("{}, {}", clock.day(sent), clock.time(sent))
    };
    let around = (!item.links.is_empty()).then(|| {
        view! {
            <Drill class="turn-to small" to=DrillTarget::Related { id: item.id.clone() }>
                "What it touches"
            </Drill>
        }
    });
    view! {
        <div
            class="sheet letter"
            data-testid="item"
            data-item-id=item.id.0
            data-call=mail.needs_reply.to_string()
        >
            <Ground />
            {mail.needs_reply.then(|| view! { <Turned why=REPLY /> })}
            <div class="margin">
                <p class="name">{mail.from.name.clone()}</p>
                <p class="small quiet">{mail.from.role}</p>
                <p class="small quiet">{when}</p>
                <p class="gist">{beside_name(&mail.gist, &mail.from.name)}</p>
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

fn digest(mail: Vec<(Email, Item)>) -> impl IntoView {
    let desk = Desk::expect();
    let count = mail.len();
    let beside = count.saturating_sub(1).clamp(1, 3).to_string();
    view! {
        <ol class="slips" data-count=count.to_string() style=("--beside", beside)>
            {mail
                .into_iter()
                .enumerate()
                .map(|(place, (mail, item))| {
                    let sent = mail.sent_ms;
                    let words = (place == 0 || count == 2)
                        .then(|| {
                            view! {
                                <span class="written pulled">{pulled(&mail.text, &mail.gist)}</span>
                            }
                        });
                    view! {
                        <li
                            class="sheet slip"
                            data-testid="item"
                            data-item-id=item.id.0.clone()
                            data-call=mail.needs_reply.to_string()
                            data-lead=(place == 0).to_string()
                        >
                            <Ground />
                            <Drill class="slip-open" to=open(&item)>
                                {mail.needs_reply.then(|| view! { <Turned why=REPLY /> })}
                                <span class="slip-from small">
                                    <b>{mail.from.name.clone()}</b>
                                    <time class="quiet">
                                        {move || desk.clock.get().stamp(sent)}
                                    </time>
                                </span>
                                <span class="gist">
                                    {beside_name(&mail.gist, &mail.from.name)}
                                </span>
                                {words}
                            </Drill>
                        </li>
                    }
                })
                .collect_view()}
        </ol>
    }
}

fn inbox(mail: Vec<(Email, Item)>) -> impl IntoView {
    let desk = Desk::expect();
    let long = mail.len() > 14;
    let clock = desk.clock.get_untracked();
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
                                {list.into_iter().map(|entry| credit(desk, entry)).collect_view()}
                            </ol>
                        </section>
                    }
                })
                .collect_view()}
        </div>
    }
}

fn credit(desk: Desk, (mail, item): (Email, Item)) -> impl IntoView {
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
                <span class="credit-name">{mail.from.name.clone()}</span>
                <span class="credit-mark">
                    {mail.needs_reply.then(|| view! { <Turned why=REPLY /> })}
                </span>
                <span class="credit-gist">
                    {move || unread().then(|| view! { <span class="unseen">"Unread. "</span> })}
                    {beside_name(&mail.gist, &mail.from.name)}
                </span>
                <time>{move || desk.clock.get().time(sent)}</time>
            </Drill>
        </li>
    }
}

#[cfg(test)]
mod tests {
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
