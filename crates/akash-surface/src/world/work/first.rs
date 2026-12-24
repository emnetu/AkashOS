//! What a project shows before anyone has opened a file: its pull requests with the chosen one
//! beside them, and below the rows what changed in its files.

use leptos::prelude::*;

use super::{
    pull::{Change, Places, tells},
    start::Brief,
    state::{FIRST, Work},
};

/// So many changed files show before the rest is counted, and so many in any case.
const MOST: usize = 8;
const LEAST: usize = 3;

#[component]
pub fn First(work: Work) -> impl IntoView {
    let pulls = work.pulls;
    let has_places = Memo::new(move |_| pulls.now.with(|now| tells(now.as_ref())));
    let has_rows = Memo::new(move |_| pulls.which.with(Option::is_some));
    let room = Memo::new(move |_| {
        let high = work
            .thing()
            .map(|thing| thing.slot.with(|slot| slot.rect.h));
        match has_rows.get() {
            true => room(high.unwrap_or_default(), pulls.choices().len()),
            false => MOST,
        }
    });
    view! {
        <div class="w-work-start" style:display=move || work.review_alone().then_some("none")>
            <Show when=move || has_places.get() || has_rows.get()>
                <Places work />
            </Show>
            <Show when=move || work.area.world.sample_day.get().is_none()>
                <Brief work room part=FIRST />
            </Show>
        </div>
        <Show when=move || has_rows.get()>
            <Change work />
        </Show>
    }
}

/// How many files fit below so many rows. For every two of them a commit shows as well.
fn room(high: f64, rows: usize) -> usize {
    const HEADINGS: f64 = 210.0;
    const ROW: f64 = 84.0;
    const LINE: f64 = 38.0;
    let left = high - HEADINGS - ROW * rows as f64;
    ((left / (1.5 * LINE)) as usize).clamp(LEAST, MOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_leave_room_for_some_files_and_a_tall_window_for_more() {
        assert_eq!(room(620.0, 5), LEAST);
        assert_eq!(room(1_100.0, 5), 8);
        assert_eq!(room(900.0, 4), 6);
    }
}
