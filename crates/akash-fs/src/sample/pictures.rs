use akash_proto::{ItemBody, Media};

use super::{Draft, today::Today, visit};
use crate::media;

struct Shot {
    id: &'static str,
    title: &'static str,
    taken_ms: i64,
    caption: &'static str,
}

fn shot(id: &'static str, title: &'static str, taken_ms: i64, caption: &'static str) -> Shot {
    Shot {
        id,
        title,
        taken_ms,
        caption,
    }
}

/// Size and colours come from the files, so new artwork needs no change here.
fn album(name: &str, place: &str, tags: &[&str], shots: Vec<Shot>) -> Vec<Draft> {
    let develop = |shot: Shot| {
        let blob = format!("{}.webp", shot.id);
        let file = media::picture(&blob)?;
        let body = ItemBody::Media(Media {
            mime: media::MIME.into(),
            width: file.width,
            height: file.height,
            caption: shot.caption.into(),
            palette: file.palette.iter().map(|colour| (*colour).into()).collect(),
            album: Some(name.into()),
            place: Some(place.into()),
            duration_ms: None,
            blob,
        });
        Some(Draft::new(shot.id, shot.title, shot.taken_ms, body).tags(tags))
    };
    shots.into_iter().filter_map(develop).collect()
}

pub(super) fn all(today: &Today) -> Vec<Draft> {
    let mut all = moth(today);
    all.extend(kura_hall(today, visit(today)));
    all.extend(paper_and_light(today));
    all.extend(kamakura(today, visit(today) + 2));
    all
}

fn moth(today: &Today) -> Vec<Draft> {
    let shots = vec![
        shot(
            "media-moth-01",
            "Moth on the table",
            today.past(-6, 18, 52),
            "The lamp glowing on a table. The paper does most of the work.",
        ),
        shot(
            "media-moth-02",
            "The hinge, close",
            today.past(-4, 11, 20),
            "Brass hinge, close enough to see the brush marks.",
        ),
        shot(
            "media-moth-03",
            "Paper grain",
            today.past(-2, 8, 45),
            "The grain of the paper shade in early light. Second try, much better.",
        ),
        shot(
            "media-moth-04",
            "Moth, off",
            today.past(-2, 9, 30),
            "The lamp switched off. Ines says it looks like it's sleeping.",
        ),
        shot(
            "media-moth-05",
            "In the window at dusk",
            today.past(-6, 19, 24),
            "The lamp in a window at dusk. Hard to say which light is the lamp and which is \
             the sky.",
        ),
        shot(
            "media-moth-06",
            "Moth from above",
            today.past(-6, 20, 10),
            "The lamp from directly above, one warm circle.",
        ),
    ];
    let tags = ["moth", "lamp", "final"];
    album("Moth, final shots", "Studio", &tags, shots)
}

fn kura_hall(today: &Today, day: i64) -> Vec<Draft> {
    let shots = vec![
        shot(
            "media-kura-01",
            "The main room",
            today.past(day, 15, 5),
            "The timber hall, empty. This is where most people will stand.",
        ),
        shot(
            "media-kura-02",
            "Long shadows",
            today.past(day, 16, 48),
            "Late sun and long shadows across the old floor.",
        ),
        shot(
            "media-kura-03",
            "The doorway",
            today.past(day, 15, 22),
            "Looking through the doorway. Shoes come off here.",
        ),
        shot(
            "media-kura-04",
            "The second room",
            today.past(day, 15, 40),
            "The second room, smaller and darker. Better for the lamp.",
        ),
    ];
    let tags = ["kura hall", "venue", "tokyo"];
    album("Kura Hall visit", "Kura Hall, Tokyo", &tags, shots)
}

fn paper_and_light(today: &Today) -> Vec<Draft> {
    let shots = vec![
        shot(
            "media-study-01",
            "Paper and light, one",
            today.past(-82, 10, 12),
            "Study of light through paper. One sheet.",
        ),
        shot(
            "media-study-02",
            "Paper and light, two",
            today.past(-82, 10, 40),
            "Study of light through paper. Two sheets, where they overlap.",
        ),
        shot(
            "media-study-03",
            "Paper and light, three",
            today.past(-79, 16, 25),
            "Study of light through paper. A fold and the shadow it keeps.",
        ),
        shot(
            "media-study-04",
            "Paper and light, four",
            today.past(-77, 17, 2),
            "Study of light through paper, late in the day.",
        ),
        shot(
            "media-study-05",
            "Paper and light, five",
            today.past(-74, 9, 33),
            "Study of light through paper. The one that became the shade.",
        ),
    ];
    let tags = ["paper", "light", "study"];
    album("Paper and light", "Studio", &tags, shots)
}

fn kamakura(today: &Today, saturday: i64) -> Vec<Draft> {
    let shots = vec![
        shot(
            "media-kamakura-01",
            "The sea at Kamakura",
            today.past(saturday, 14, 16),
            "The sea, and nobody asking about hinges.",
        ),
        shot(
            "media-kamakura-02",
            "Path up the hill",
            today.past(saturday + 1, 10, 50),
            "The hillside path. Noor said ten minutes. It was forty.",
        ),
        shot(
            "media-kamakura-03",
            "Evening train",
            today.past(saturday + 1, 17, 58),
            "From the train window, on the way back in the evening.",
        ),
    ];
    let tags = ["kamakura", "weekend", "travel"];
    album("Kamakura weekend", "Kamakura", &tags, shots)
}
