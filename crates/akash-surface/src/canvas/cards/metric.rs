//! Numbers: one with the ground it stands on, several one behind the other, or one with
//! something to reach.

use akash_figures::{Frame, Line};
use akash_proto::{Card, DrillTarget};
use leptos::prelude::*;

use super::{
    Around, Drill,
    agenda::dune,
    chart::{Chart, Form},
    format::typeset,
    grain::{Grain, MIST},
    measure::{Asked, Told, hill, px, silence},
    range::Range,
};

pub fn draw(card: Card, around: &Around) -> impl IntoView {
    let asked = Asked::all(&card, around);
    if card.variant == "strip" {
        return view! { <Range asked compare=false /> }.into_any();
    }
    let Some(asked) = asked.into_iter().next() else {
        return ().into_any();
    };
    let aims = card.variant == "goal" && asked.metric.goal.is_some();
    match asked.window.days {
        1 if aims => day(&asked).into_any(),
        _ if aims => view! { <Chart asked form=Form::Goal /> }.into_any(),
        _ => stat(asked, card.drill, around).into_any(),
    }
}

/// The figure and where it came from. On its own the ground leads on, in company all of it.
fn stat(asked: Asked, drill: Option<DrillTarget>, around: &Around) -> impl IntoView + use<> {
    let Some(reading) = asked.reading() else {
        return silence(&asked).into_any();
    };
    let id = asked.item.id.clone();
    let name = asked.name();
    let (said, more) = asked.told(&reading);
    let story = asked.metric.story.as_deref().map(typeset);
    let story = story.filter(|_| around.alone && around.said.is_none());
    let [from, to] = [reading.from_ms, reading.to_ms].map(|at_ms| asked.end(at_ms));

    let size = RwSignal::new((0.0, 0.0));
    let line = Memo::new(move |_| {
        let (width, height) = size.get();
        let frame = Frame::new(width, height).inset(6.0, 5.0, 0.0, 0.0);
        let line = (width > 0.0).then(|| Line::of(&asked.metric, asked.window, frame));
        line.flatten()
    });
    let shapes = Signal::derive(move || {
        line.with(|line| line.as_ref().map(|line| hill(line, 1.75, 24.0)))
            .unwrap_or_default()
    });
    let latest = move || {
        let spot = line.with(|line| line.as_ref()?.spots.last().cloned());
        spot.map(|spot| {
            view! {
                <i
                    class="dot"
                    data-open=spot.unfinished.to_string()
                    style=("--x", px(spot.x))
                    style=("--y", px(spot.y))
                ></i>
            }
        })
    };
    let ground = view! {
        <Grain shapes size foot=MIST />
        {latest}
    };

    let way = drill.unwrap_or_else(|| DrillTarget::Item { id: id.clone() });
    let further = match &way {
        DrillTarget::Ask { request } => typeset(request),
        _ => format!("Open {name}"),
    };
    let (open, ground) = if around.alone {
        let ground = view! {
            <Drill class="ground-of" to=way>
                <span class="unseen">{further}</span>
                {ground}
            </Drill>
        };
        (None, ground.into_any())
    } else {
        let ground = view! {
            <div class="ground-of" aria-hidden="true">
                {ground}
            </div>
        };
        (Some(way), ground.into_any())
    };
    view! {
        <div class="reading stat" data-testid="item" data-item-id=id.0>
            <Told text=reading.text said more open />
            {story.map(|story| view! { <p class="told-story small">{story}</p> })}
            {ground}
            <p class="ends small quiet" aria-hidden="true">
                <span>{from}</span>
                <span>{to}</span>
            </p>
        </div>
    }
    .into_any()
}

/// A single day and what it was meant to be: sand poured as far as it came.
fn day(asked: &Asked) -> impl IntoView + use<> {
    let Some((reading, goal)) = asked
        .reading()
        .and_then(|reading| Some((reading.clone(), reading.goal?)))
    else {
        return silence(asked).into_any();
    };
    let id = asked.item.id.clone();
    let (said, more) = asked.told(&reading);
    let size = RwSignal::new((0.0, 0.0));
    let track = goal.track(1.0);
    let shapes = Signal::derive(move || match size.get() {
        (0.0, _) => Vec::new(),
        size => dune(size, track.value, track.target),
    });
    let share = format!("{:.2}%", track.target * 100.0);
    view! {
        <div class="reading" data-testid="item" data-item-id=id.0>
            <Told text=reading.text said more />
            <div class="pour" style=("--share", share)>
                <Grain shapes size foot=2.0 />
                <p class="small">
                    <span>{format!("Goal {}", goal.text)}</span>
                </p>
            </div>
        </div>
    }
    .into_any()
}
