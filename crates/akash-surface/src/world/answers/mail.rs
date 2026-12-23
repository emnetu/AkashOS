//! Mail: what came and what it wants, and one whole letter.

use akash_proto::{Email, Item, ItemAction, ItemBody};
use leptos::prelude::*;

use super::{
    Drill, Here, Way,
    parts::{Head, Heading, Text},
};
use crate::canvas::cards::{
    email::{Slip, level},
    format::typeset,
};

/// Two columns need this much, or their lines get too short to read.
const TWO: f64 = 800.0;

/// Every message on its own: who, what it is about, and the words that matter.
pub fn digest(head: Head, items: Vec<Item>, heard: &str, alone: bool, room: f64) -> AnyView {
    let mail: Vec<(Email, Item)> = items
        .into_iter()
        .filter_map(|item| match &item.body {
            ItemBody::Email(mail) => Some((mail.clone(), item)),
            _ => None,
        })
        .collect();
    let count = mail.len();
    // What is true of all of them is said once, above.
    let all_wait = mail.iter().all(|(mail, _)| mail.needs_reply);
    let mut slips: Vec<_> = mail
        .into_iter()
        .enumerate()
        .map(|(place, it)| Slip::new(place, count, it, heard))
        .collect();
    let others = if alone && count > 1 && room >= TWO {
        let tall: Vec<_> = slips.iter().map(Slip::tall).collect();
        slips.split_off(level(&tall).max(1))
    } else {
        Vec::new()
    };
    let draw = |slips: Vec<Slip>| {
        let slips = slips.into_iter();
        let slips = slips.map(|slip| view! { <Message slip plane=alone waits=!all_wait /> });
        view! { <div class="w-answer-slips">{slips.collect_view()}</div> }
    };
    let two = !others.is_empty();
    view! {
        <Heading head />
        <div class="w-answer-mail" data-two=two.then_some("")>
            {draw(slips)}
            {two.then(|| draw(others))}
        </div>
    }
    .into_any()
}

#[component]
fn Message(slip: Slip, plane: bool, waits: bool) -> impl IntoView {
    let here = Here::expect();
    let Slip {
        lead,
        mail,
        item,
        gist,
        words,
    } = slip;
    let Email {
        from,
        sent_ms,
        needs_reply,
        ..
    } = mail;
    let id = item.id.to_string();
    let way = Way::item(&item);
    let label = format!(
        "Read the letter from {}: {}",
        from.name,
        typeset(&item.title)
    );
    let when = move || {
        let sent = here.clock.get().stamp(sent_ms);
        match here.now(&item).body {
            ItemBody::Email(mail) if mail.unread => format!("Unread \u{b7} {sent}"),
            _ => sent,
        }
    };
    view! {
        <article
            class="w-answer-slip"
            class:plane=plane
            data-lead=lead.then_some("")
            data-testid="item"
            data-item-id=id
        >
            <p class="line w-answer-from">
                <strong>{from.name}</strong>
                {from.address.map(|address| view! { <span>{address}</span> })}
                <time class="tail">{when}</time>
            </p>
            {gist.map(|gist| view! { <p class="w-answer-gist">{gist}</p> })}
            {words.map(|words| view! { <blockquote>{words}</blockquote> })}
            <p class="line">
                <Drill way label>
                    "Read the letter"
                </Drill>
                {(needs_reply && waits).then(|| view! { <span class="needs tail">"Needs a reply"</span> })}
            </p>
        </article>
    }
}

/// The whole letter. Who wrote it and when stands above it.
pub fn letter(items: Vec<Item>) -> AnyView {
    let here = Here::expect();
    let letter = items.into_iter().find_map(|item| match &item.body {
        ItemBody::Email(mail) => Some((mail.text.clone(), item)),
        _ => None,
    });
    let Some((text, item)) = letter else {
        return ().into_any();
    };
    let name = format!("The letter: {}", typeset(&item.title));
    let related = (!item.links.is_empty()).then(|| Way::related(&item));
    let id = item.id.to_string();
    let unread = Memo::new({
        let item = item.clone();
        move |_| matches!(here.now(&item).body, ItemBody::Email(mail) if mail.unread)
    });
    let turn = move |_| {
        let read = unread.get_untracked();
        here.act(&item, ItemAction::SetRead { read });
    };
    let word = move || {
        if unread.get() {
            "Mark as read"
        } else {
            "Mark as unread"
        }
    };
    view! {
        <article class="w-answer-letter" data-testid="item" data-item-id=id>
            <Text text name />
            <p class="line">
                <button type="button" class="link" on:click=turn>
                    {word}
                </button>
                {related.map(|way| view! { <Drill way>"See what goes with it"</Drill> })}
            </p>
        </article>
    }
    .into_any()
}
