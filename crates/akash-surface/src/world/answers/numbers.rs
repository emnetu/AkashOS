//! Numbers, in the form that fits them: one of them over its days, or several below each
//! other. The figure is in the sentence, so a picture never has to say how much it is.

mod days;
#[cfg(test)]
mod tests;
mod together;

use akash_figures::Reading;
use akash_proto::Card;
use leptos::prelude::*;

use super::parts::{Change, Figure, Form, Head, Number};
use crate::canvas::cards::{
    Around, TOLD,
    format::{capital, count, first, typeset},
    measure::{Asked, reached},
};

/// `None` when there is something else in the card. Then a table shows all of it.
pub fn piece(card: &Card, head: Head, around: &Around, offset_min: i32) -> Option<AnyView> {
    let asked = Asked::of(card, around, offset_min);
    if asked.len() < card.items.len() {
        return None;
    }
    match asked.as_slice() {
        [] => None,
        [asked] => {
            let whole = around.alone && TOLD.contains(&card.variant.as_str());
            let name = head.says.filter(|_| !whole);
            Some(one(asked, &card.variant, whole, name))
        }
        several => together::draw(several, &card.variant, head),
    }
}

/// Sleep is recorded on the morning after.
fn by_night(asked: &Asked) -> bool {
    asked.name().eq_ignore_ascii_case("sleep")
}

/// How many days from one name below a picture to the next: weeks, when there are many.
fn every(days: usize) -> usize {
    match days {
        0..=8 => 1,
        9..=14 => 2,
        many => many.div_ceil(6).div_ceil(7) * 7,
    }
}

/// The sentence with the figure in it, and what has to be said with it.
pub fn sentence(asked: &Asked) -> (String, Option<String>) {
    let split = |whole: &str, more: Option<String>| {
        let (heading, rest) = first(whole);
        let rest = [rest.map(str::to_owned), more].into_iter().flatten();
        let rest = rest.reduce(|a, b| format!("{a} {b}"));
        (bound(&typeset(heading)), rest.as_deref().map(typeset))
    };
    let Some(reading) = asked.reading() else {
        let nothing = format!("Nothing was recorded for {} then.", asked.name());
        return split(asked.said.as_deref().unwrap_or(&nothing), None);
    };
    let figure = reading.text.to_string();
    let (told, more) = asked.told(&reading);
    match &asked.said {
        // It says something about the number, but not how much it is.
        Some(said) if !said.contains(&figure) => {
            split(said, more.map(|more| format!("{figure} {more}")))
        }
        Some(said) => split(said, more),
        None => {
            // "Moth preorders in the last 30 days" is a name and no sentence yet.
            let name = asked.name();
            let mut over = told.strip_prefix(&name).unwrap_or(&told).to_owned();
            if by_night(asked) {
                over = over.replacen(" today.", " last night.", 1);
            }
            split(&format!("{name}: {figure}{over}"), more)
        }
    }
}

/// The same words, but a number stays on one line with the word after it.
fn bound(text: &str) -> String {
    let words = text.split_inclusive(' ').map(|word| {
        let number = word.strip_suffix(' ');
        let number = number.filter(|word| word.ends_with(|c: char| c.is_ascii_digit()));
        number.map_or_else(|| word.to_owned(), |number| format!("{number}\u{a0}"))
    });
    words.collect()
}

/// One number. If it is the whole answer, its sentence is over the page.
fn one(asked: &Asked, variant: &str, whole: bool, name: Option<String>) -> AnyView {
    let id = asked.item.id.0.clone();
    let reading = asked.reading();
    let days = days::draw(asked, variant);
    let known = reading.as_ref().zip(days.as_ref());
    let about = known.map(|(reading, days)| about(asked, reading, days));
    let head = if whole {
        Head { says: None, about }
    } else {
        let (says, rest) = sentence(asked);
        // A name of its own says why the number is here.
        let name = name.filter(|name| {
            let own = [says.to_lowercase(), asked.name().to_lowercase()];
            !own.iter().any(|own| own.contains(&name.to_lowercase()))
        });
        Head {
            says: Some(match name {
                Some(name) => format!("{name}: {says}"),
                None => says,
            }),
            about: rest.or(about),
        }
    };
    let shown = match (days, reading) {
        (Some(days), _) => view! { <Change head picture=days.picture /> }.into_any(),
        // Without days there is only the figure, and over the page it is said already.
        (None, Some(reading)) if !whole => {
            let (says, more) = asked.told(&reading);
            let figure = Figure::from(&reading.text);
            view! { <Number figure says more main=false /> }.into_any()
        }
        (None, None) if !whole => view! { <p class="says">{head.says}</p> }.into_any(),
        _ => ().into_any(),
    };
    view! {
        <div class="one" data-testid="item" data-item-id=id>
            {shown}
        </div>
    }
    .into_any()
}

/// What can be seen in the picture and isn't in the sentence over it.
fn about(asked: &Asked, reading: &Reading, days: &days::Drawn) -> String {
    let picture = &days.picture;
    let missing = picture.days.iter().filter(|day| day.missing).count();
    let gaps = (missing > 0).then(|| {
        let all = count(picture.days.len() as i64);
        let missing = count(missing as i64);
        format!("Nothing was recorded on {missing} of the {all} days.")
    });
    let goal = reading.goal.as_ref().filter(|_| picture.goal.is_some());
    let goal = goal.and_then(reached);
    let goal = goal.map(|said| {
        let said = said.replace("reached it", "reached the goal");
        if by_night(asked) {
            said.replace("days", "nights")
        } else {
            said
        }
    });
    let grains = matches!(picture.form, Form::Piles { .. }).then(|| {
        if asked.window.days == 1 {
            "Each grain is one of them, and the days before are paler.".to_owned()
        } else {
            format!("Each grain is one of the {}.", reading.text)
        }
    });
    let mut said: Vec<String> = [gaps, goal, grains].into_iter().flatten().collect();
    // With a value below every day, everybody sees which of them is the highest.
    if said.is_empty() || !days.roomy {
        let told = asked.said.as_deref().unwrap_or_default();
        let new = days.ends.iter().find(|(figure, _)| !told.contains(figure));
        said.extend(new.map(|(_, said)| said.clone()));
    }
    said.truncate(2);
    typeset(&capital(&said.join(" ")))
}
