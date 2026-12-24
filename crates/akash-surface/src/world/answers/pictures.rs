//! Pictures. One is as large as there is room for it, an album stands in a row, and of
//! several albums each has a line.

use akash_proto::{Card, Emphasis, Item, ItemBody, Media, ViewSpec};
use leptos::prelude::*;

use super::{
    Here, Way,
    parts::{Album, Head, Large, Pictures, Room, Shot},
    room::WIDE,
    said::facts,
};
use crate::canvas::{
    cards::{
        Around,
        format::{Clock, count, typeset},
    },
    frame::WHOLE,
};

/// What the name of an album takes, before its pictures.
const NAMES: f64 = 200.0;
/// What the headline and the foot of an answer leave in a window.
const HIGH: f64 = 510.0;
/// How high a picture gets when it is the answer, when it was chosen from the answer, and
/// beside other things.
const ONLY: f64 = 540.0;
const LARGE: f64 = 440.0;
const BESIDE: f64 = 340.0;

/// `None` when there is something else in the card. Then a table shows all of it.
pub fn piece(card: &Card, head: Head, around: &Around) -> Option<AnyView> {
    let clock = Here::expect().clock.get_untracked();
    let shots = card.items.iter().map(|item| shot(item, clock));
    let shots = shots.collect::<Option<Vec<_>>>()?;
    if let [shot] = shots.as_slice() {
        let titled = around.alone && WHOLE.contains(&card.variant.as_str());
        let tall = if around.alone { ONLY } else { BESIDE };
        let (id, shot) = (shot.id.clone(), shot.clone());
        let one = view! {
            <section class="part pictures" data-testid="item" data-item-id=id>
                <Large shots=vec![shot] at=Signal::stored(0) tall beside=around.alone titled />
            </section>
        };
        return Some(one.into_any());
    }
    let large = if around.alone { LARGE } else { BESIDE };
    let whole = format!("All {}", count(shots.len() as i64));
    let name = head.says.clone().unwrap_or_else(|| typeset(&around.title));
    let several = grouped(&card.items).filter(|_| around.alone);
    let several = several.map(|albums| albums.into_iter().map(|one| album(one, clock)).collect());
    let room = match (&several, around.alone) {
        (Some(_), _) => Room {
            wide: WIDE - NAMES,
            high: HIGH,
            most: 160.0,
            large,
            alone: true,
        },
        (None, true) => Room {
            wide: WIDE,
            high: HIGH,
            most: 400.0,
            large,
            alone: true,
        },
        (None, false) => {
            // What was asked for first gets the room, and the rest stays a strip.
            let (high, most) = match card.emphasis {
                Emphasis::Hero => (460.0, 300.0),
                Emphasis::Regular | Emphasis::Quiet => (150.0, 130.0),
            };
            Room {
                wide: WIDE / 2.0,
                high,
                most,
                large,
                alone: false,
            }
        }
    };
    // The line that is read says when and where, until something is read.
    let head = Head {
        about: head.about.or_else(|| {
            let about = about(&card.items.iter().collect::<Vec<_>>(), clock);
            (!around.alone && !about.is_empty()).then(|| about.join(" \u{b7} "))
        }),
        ..head
    };
    let albums = several.unwrap_or_else(|| {
        vec![Album {
            name,
            about: Vec::new(),
            way: None,
            shots,
        }]
    });
    Some(view! { <Pictures head albums room all=whole /> }.into_any())
}

fn shot(item: &Item, clock: Clock) -> Option<Shot> {
    let media = pictured(item)?;
    let says = typeset(&media.caption);
    Some(Shot {
        id: item.id.to_string(),
        source: format!("/media/{}", media.blob),
        name: typeset(&item.title),
        says: (!says.is_empty()).then_some(says),
        facts: facts(item, clock)
            .into_iter()
            .map(|(_, fact)| fact)
            .collect(),
        ratio: match (media.width, media.height) {
            (0, _) | (_, 0) => 1.5,
            (wide, high) => f64::from(wide) / f64::from(high),
        },
        colour: media.palette.first().cloned(),
        way: (!item.links.is_empty()).then(|| Way::related(item)),
    })
}

fn pictured(item: &Item) -> Option<&Media> {
    match &item.body {
        ItemBody::Media(media) if media.mime.starts_with("image/") => Some(media),
        _ => None,
    }
}

/// The pictures of each album, if most are in one with others. Otherwise a name would stand
/// before every single picture.
fn grouped(items: &[Item]) -> Option<Vec<(&str, Vec<&Item>)>> {
    let mut albums: Vec<(&str, Vec<&Item>)> = Vec::new();
    for item in items {
        let name = pictured(item)?.album.as_deref()?;
        match albums.iter_mut().find(|(other, _)| *other == name) {
            Some((_, items)) => items.push(item),
            None => albums.push((name, vec![item])),
        }
    }
    (albums.len() > 1 && items.len() >= 2 * albums.len()).then_some(albums)
}

/// Whether these words only name the albums. Each has its name before its pictures already.
pub fn are_names(view: &ViewSpec, said: &str) -> bool {
    let [card] = view.cards.as_slice() else {
        return false;
    };
    let Some(albums) = grouped(&card.items) else {
        return false;
    };
    let names = albums.into_iter().map(|(name, _)| name);
    let left = names.fold(said.to_owned(), |left, name| left.replace(name, ""));
    let mut left = left.split(|sign: char| !sign.is_alphanumeric());
    left.all(|word| matches!(word, "" | "and"))
}

fn album((name, items): (&str, Vec<&Item>), clock: Clock) -> Album {
    Album {
        name: typeset(name),
        about: about(&items, clock),
        way: Some(Way::ask(&format!("Show all photos of {name}"))),
        shots: items.iter().filter_map(|item| shot(item, clock)).collect(),
    }
}

/// "29 November" and "Small Hours, the studio". How many there are can be seen.
fn about(items: &[&Item], clock: Clock) -> Vec<String> {
    let place = |item: &Item| pictured(item).and_then(|media| media.place.clone());
    let first = items.first().and_then(|item| place(item));
    let shared = first.filter(|first| items.iter().all(|item| place(item).as_ref() == Some(first)));
    let about = [taken(items, clock), shared.as_deref().map(typeset)];
    about.into_iter().flatten().collect()
}

/// "29 November", or "16 to 17 November".
fn taken(items: &[&Item], clock: Clock) -> Option<String> {
    let all = items.iter().map(|item| item.created_ms);
    let (first, last) = (all.clone().min()?, all.max()?);
    Some(match clock.days_away(first) {
        day if day != clock.days_away(last) => clock.span(first, last),
        -6..=6 => clock.day(first),
        _ => {
            let (date, month) = clock.date(first);
            format!("{date} {month}")
        }
    })
}

#[cfg(test)]
mod tests {
    use akash_proto::{CardKind, Emphasis, Layout, Provenance};

    use super::*;

    const DAY: i64 = 86_400_000;
    /// 16 December 2025, midnight.
    const TODAY: i64 = 20_438 * DAY;

    fn clock() -> Clock {
        Clock {
            now_ms: TODAY,
            offset_min: 0,
        }
    }

    fn photo(album: Option<&str>, days_ago: i64) -> Item {
        Item {
            id: "photo".into(),
            title: "The hall".into(),
            created_ms: TODAY - days_ago * DAY,
            updated_ms: TODAY,
            tags: Vec::new(),
            links: Vec::new(),
            sample: true,
            body: ItemBody::Media(Media {
                blob: "hall.webp".into(),
                mime: "image/webp".into(),
                width: 1600,
                height: 900,
                caption: String::new(),
                palette: Vec::new(),
                album: album.map(Into::into),
                place: Some("Tokyo".into()),
                duration_ms: None,
            }),
        }
    }

    #[test]
    fn albums_have_a_line_each_only_where_most_pictures_share_one() {
        let of = |albums: &[Option<&str>]| -> Vec<Item> {
            albums.iter().map(|album| photo(*album, 30)).collect()
        };
        let (hall, sea) = (Some("Hall"), Some("Sea"));
        let many = of(&[hall, sea, hall, sea]);
        let albums = grouped(&many).expect("two albums");
        let counts: Vec<_> = albums
            .iter()
            .map(|(name, all)| (*name, all.len()))
            .collect();
        assert_eq!(counts, [("Hall", 2), ("Sea", 2)]);
        assert!(grouped(&of(&[hall, hall])).is_none(), "one album");
        assert!(
            grouped(&of(&[hall, sea, hall])).is_none(),
            "a name for one picture"
        );
        assert!(
            grouped(&of(&[hall, hall, sea, sea, None])).is_none(),
            "one has no album"
        );
    }

    #[test]
    fn an_album_says_when_its_pictures_were_taken_and_not_when_they_were_changed() {
        for (ago, said) in [
            ([30, 30], "16 November"),
            ([30, 29], "16 to 17 November"),
            ([1, 1], "Yesterday"),
        ] {
            let photos = ago.map(|ago| photo(Some("Hall"), ago));
            let album = album(("Hall", photos.iter().collect()), clock());
            assert_eq!(album.about, [said, "Tokyo"]);
        }
    }

    #[test]
    fn the_names_of_albums_are_not_said_twice() {
        let albums = ["Hall and garden", "Sea"];
        let items = albums
            .iter()
            .flat_map(|name| [photo(Some(name), 30), photo(Some(name), 30)]);
        let card = Card {
            id: "c0".into(),
            kind: CardKind::Media,
            variant: "grid".into(),
            emphasis: Emphasis::Hero,
            title: None,
            note: None,
            items: items.collect(),
            window_days: None,
            window_ended_days_ago: None,
            window_against: None,
            drill: None,
        };
        let view = ViewSpec {
            version: 1,
            id: "v".into(),
            title: "Photos".into(),
            summary: None,
            layout: Layout::Gallery,
            words: None,
            provenance: Provenance::Local,
            cards: vec![card],
            request: String::new(),
            followups: Vec::new(),
            created_ms: TODAY,
            evidence: None,
        };
        assert!(are_names(&view, "“Hall and garden” and “Sea”."));
        assert!(!are_names(
            &view,
            "“Hall and garden” and “Sea”, both from November."
        ));
    }
}
