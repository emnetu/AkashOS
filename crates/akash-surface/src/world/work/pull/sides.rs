//! What stands side by side: before and after, or two changes that do the same. Nothing says
//! faster what a pull request is about.

use akash_proto::{
    PictureOf, PictureSize, PullMerged, PullPicture, PullRequest, PullShot, PullWaiting,
};
use leptos::prelude::*;

use super::{Pulls, paths::Paths, speaks, words};
use crate::{
    live::{self, Picture},
    world::work::{back, state::Work},
};

/// So many pictures are asked for before someone chooses what they belong to.
const SHOTS: usize = 24;

#[derive(Clone, PartialEq)]
enum Beside {
    /// Somebody else's went in, so both say what they do.
    Another(u64, Box<PullMerged>),
    Shots(PullPicture),
    /// Nobody made a picture of it.
    Nothing,
}

impl Beside {
    fn of(pull: &PullRequest) -> Self {
        let another = |other| Self::Another(pull.number, Box::new(other));
        let same = pull.same_work.iter().find(|other| other.merged);
        let same = same.map(|other| PullMerged {
            number: other.number,
            title: other.title.clone(),
            by: other.by.clone(),
            at_ms: other.at_ms,
            address: other.address.clone(),
        });
        let rival = || pull.conflicts.iter().find_map(|one| one.with.clone());
        same.map(another)
            .or_else(|| shots(&pull.pictures))
            .or_else(|| rival().map(another))
            .unwrap_or(Self::Nothing)
    }

    fn of_next(next: &PullWaiting) -> Self {
        shots(&next.pictures).unwrap_or(Self::Nothing)
    }

    /// How many there are, and how much wider than high.
    fn shape(&self) -> Option<(usize, f64)> {
        match self {
            Self::Another(..) => Some((2, 1.7)),
            Self::Shots(PullPicture { before, after }) => {
                let ratios: Vec<f64> = before.iter().chain(after).map(ratio).collect();
                let tallest = ratios.iter().copied().reduce(f64::min);
                Some((ratios.len(), tallest.unwrap_or(1.6)))
            }
            Self::Nothing => None,
        }
    }

    /// How high it gets with all the width there is. `work.css` knows what is widest.
    fn height(&self) -> Option<String> {
        let (many, ratio) = self.shape()?;
        let widest = match self {
            Self::Another(..) => "var(--card)",
            _ => "var(--shot)",
        };
        let gaps = many.saturating_sub(1);
        let each = format!("(var(--right) - {gaps} * var(--space-4)) / {many}");
        Some(format!("min({widest}, {each}) / {ratio}"))
    }
}

fn shots(pictures: &[PullPicture]) -> Option<Beside> {
    let has_any = |one: &&PullPicture| one.before.is_some() || one.after.is_some();
    pictures.iter().find(has_any).cloned().map(Beside::Shots)
}

fn ratio(shot: &PullShot) -> f64 {
    match (shot.width, shot.height) {
        (0, _) | (_, 0) => 1.6,
        // Of a very tall one only the top is read, as far as it helps to compare.
        (width, height) => (f64::from(width) / f64::from(height)).max(0.75),
    }
}

impl Pulls {
    /// As much height as the tallest comparison here needs. The buttons are below it, so they
    /// stand at the same spot for each of them. News doesn't move them for whoever is here.
    pub fn tallest(&self) -> Memo<Option<String>> {
        let pulls = *self;
        Memo::new(move |was: Option<&Option<String>>| {
            let was = was.cloned().flatten();
            if was.is_some() && pulls.is_here.get() {
                return was;
            }
            let mut all: Vec<String> = pulls.now.with(|now| {
                let next = now.as_ref()?.next.iter().map(Beside::of_next);
                let rows = pulls.rows.get();
                let rows = rows.iter().map(|row| Beside::of(&row.pull));
                Some(rows.chain(next).filter_map(|one| one.height()).collect())
            })?;
            all.sort_unstable();
            all.dedup();
            all.push("var(--least)".to_owned());
            Some(format!("max({})", all.join(", ")))
        })
    }

    /// Asks for the pictures of every row, so what someone chooses next is there at once.
    pub fn see_ahead(&self) {
        let pulls = *self;
        let shots = Memo::new(move |_| {
            if !pulls.is_here.get() {
                return Vec::new();
            }
            let rows = pulls.rows.get();
            let next = pulls
                .now
                .with(|now| now.as_ref().map(|now| now.next.clone()));
            let next = next.unwrap_or_default();
            let sides = rows.iter().map(|row| Beside::of(&row.pull));
            let sides = sides.chain(next.iter().map(Beside::of_next));
            let shots = sides.filter_map(|one| match one {
                Beside::Shots(PullPicture { before, after }) => Some([before, after]),
                _ => None,
            });
            shots.flatten().flatten().take(SHOTS).collect::<Vec<_>>()
        });
        Effect::new(move |_| {
            shots.with(|shots| {
                shots
                    .iter()
                    .for_each(|shot| drop(live::made(picture_of(shot))))
            });
        });
    }
}

#[component]
pub fn Sides(work: Work) -> impl IntoView {
    let pulls = work.pulls;
    let of = move |pull: fn(&PullRequest) -> String, next: fn(&PullWaiting) -> String| {
        let chosen = pulls.chosen.with(|row| Some(pull(&row.as_ref()?.pull)));
        chosen.or_else(|| pulls.waiting.with(|one| Some(next(one.as_ref()?))))
    };
    let what = Memo::new(move |_| of(speaks::what, speaks::what_next));
    let beside = Memo::new(move |_| {
        let chosen = pulls
            .chosen
            .with(|row| Some(Beside::of(&row.as_ref()?.pull)));
        chosen.or_else(|| {
            pulls
                .waiting
                .with(|one| Some(Beside::of_next(one.as_ref()?)))
        })
    });
    let is_told = move || beside.with(|beside| matches!(beside, Some(Beside::Another(..))));
    let sides = move || {
        let beside = beside.get()?;
        let Some((many, ratio)) = beside.shape() else {
            return Some(view! { <Paths work /> }.into_any());
        };
        let is_card = matches!(beside, Beside::Another(..)).then_some("");
        let sides = match beside {
            Beside::Another(yours, other) => told(work, yours, *other, what).into_any(),
            Beside::Shots(PullPicture { before, after }) => {
                let is = if before.is_some() { "After" } else { "New" };
                view! {
                    {before.map(|shot| view! { <Shown work shot is="Before" /> })}
                    {after.map(|shot| view! { <Shown work shot is /> })}
                }
                .into_any()
            }
            Beside::Nothing => ().into_any(),
        };
        let (many, ratio) = (many.to_string(), ratio.to_string());
        let pair = view! {
            <div
                class="w-work-pair"
                data-told=is_card
                style=("--many", many)
                style=("--ratio", ratio)
            >
                {sides}
            </div>
        };
        Some(pair.into_any())
    };
    view! {
        <Show when=move || !is_told()>
            <p class="w-work-what"><bdi>{what}</bdi></p>
        </Show>
        {sides}
    }
}

fn told(work: Work, yours: u64, other: PullMerged, what: Memo<Option<String>>) -> impl IntoView {
    let since = move || words::when(other.at_ms, &back::clock(work.area.world));
    let caption = format!(", {}. In since ", other.number);
    view! {
        <figure>
            <p class="plane"><bdi>{what}</bdi></p>
            <figcaption>{format!("Yours, {yours}")}</figcaption>
        </figure>
        <figure>
            <p class="plane"><bdi>{other.title.0}</bdi></p>
            <figcaption>"By " <bdi>{other.by.name.0}</bdi> {caption} {since} "."</figcaption>
        </figure>
    }
}

/// How large a picture is asked for. A small one is as wide as it stands in most windows.
pub fn picture_of(shot: &PullShot) -> PictureOf {
    const WIDE: f64 = 2_200.0;
    let width = window().inner_width().ok().and_then(|width| width.as_f64());
    let points = width.unwrap_or_default() * window().device_pixel_ratio();
    let is_small = points < WIDE;
    PictureOf {
        made_id: shot.made_id.clone(),
        size: if is_small {
            PictureSize::Small
        } else {
            PictureSize::Whole
        },
    }
}

/// A picture in the place it takes, there or not, so nothing moves when it comes.
#[component]
fn Shown(work: Work, shot: PullShot, is: &'static str) -> impl IntoView {
    let picture = live::made(picture_of(&shot));
    let coming = picture.clone();
    let is_lost = move || picture.with(|picture| *picture == Picture::Lost);
    let when = move || words::when(shot.at_ms, &back::clock(work.area.world));
    let alt = match is {
        "Before" => "What it looked like before",
        _ => "What it looks like with this change",
    };
    let source = move || coming.with(Picture::source);
    let own = ratio(&shot).to_string();
    view! {
        <figure>
            <div class="w-work-shot" style=("--own", own)>
                <img src=source alt=alt decoding="sync" draggable="false" />
                <Show when=is_lost>
                    <p>"This picture isn't there any more."</p>
                </Show>
            </div>
            <figcaption>{is} ", " {when}</figcaption>
        </figure>
    }
}
