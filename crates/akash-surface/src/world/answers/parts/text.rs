//! Text to read, however long it is.

use leptos::prelude::*;

use crate::{
    canvas::cards::format::typeset,
    world::{answers::Here, state::World},
};

/// Longer text scrolls in a place of its own.
const FITS: usize = 1_800;
/// Drawn at once. The rest follows, one piece in each frame.
const AT_ONCE: usize = 6_000;
const PIECE: usize = 4_000;
/// No paragraph is longer. A machine writes a megabyte without a single break.
const PARAGRAPH: usize = 2_000;

#[component]
pub fn Text(
    text: String,
    /// What the text is, for someone who comes to it by keyboard.
    #[prop(into)]
    name: String,
) -> impl IntoView {
    let Here { world, .. } = Here::expect();
    let long = text.len() > FITS;
    let paragraphs = paragraphs(&text);
    let drawn = RwSignal::new(reach(&paragraphs, 0, AT_ONCE));
    let paragraphs = StoredValue::new(paragraphs);
    draw_on(world, paragraphs, drawn);
    let paragraph = move |at: usize| {
        let text = paragraphs.with_value(|all| all.get(at).map(|text| typeset(text)));
        view! { <p>{text}</p> }
    };
    view! {
        <div
            class="w-answer-text"
            data-long=long.then_some("")
            data-field=long.then_some("letter")
            tabindex=long.then_some("0")
            role=long.then_some("region")
            aria-label=long.then_some(name)
        >
            <For each=move || 0..drawn.get() key=|at| *at children=paragraph />
        </div>
    }
}

/// A frame draws a piece and asks for the next one.
fn draw_on(world: World, paragraphs: StoredValue<Vec<String>>, drawn: RwSignal<usize>) {
    let next = paragraphs.try_with_value(|all| {
        let from = drawn.try_get_untracked()?;
        (from < all.len()).then(|| reach(all, from, PIECE))
    });
    let Some(Some(next)) = next else { return };
    world.slices.add(move || {
        // A letter that was closed gives nothing back to draw on.
        if drawn.try_set(next).is_none() {
            draw_on(world, paragraphs, drawn);
        }
    });
}

/// How many paragraphs are drawn after some more characters. Always at least one more.
fn reach(paragraphs: &[String], from: usize, room: usize) -> usize {
    let mut left = room;
    let more = paragraphs[from..].iter().take_while(|text| {
        let fits = left > 0;
        left = left.saturating_sub(text.len());
        fits
    });
    from + more.count()
}

fn paragraphs(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for mut left in text.split("\n\n").map(str::trim) {
        while left.len() > PARAGRAPH {
            let mut end = PARAGRAPH;
            while !left.is_char_boundary(end) {
                end -= 1;
            }
            let end = left[..end].rfind(char::is_whitespace).unwrap_or(end).max(1);
            found.push(left[..end].to_owned());
            left = left[end..].trim_start();
        }
        if !left.is_empty() {
            found.push(left.to_owned());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{PARAGRAPH, paragraphs, reach};

    #[test]
    fn nothing_of_a_long_text_is_lost() {
        let words = "Schr\u{f6}der writes and writes. ".repeat(9_000);
        let endless = "\u{e4}".repeat(9_000);
        let text = format!("Hello\n\n{words}\n\n\n{endless}\n\nTheo");
        let cut = paragraphs(&text);
        assert!(cut.iter().all(|one| one.len() <= PARAGRAPH));
        let bare = |text: &str| text.split_whitespace().collect::<String>();
        assert_eq!(bare(&cut.concat()), bare(&text));
    }

    #[test]
    fn every_piece_goes_further() {
        let all: Vec<String> = ["a".repeat(9_000), "b".into(), "c".into()].into();
        assert_eq!(reach(&all, 0, 4_000), 1);
        assert_eq!(reach(&all, 1, 4_000), 3);
        assert_eq!(reach(&all, 3, 4_000), 3);
    }
}
