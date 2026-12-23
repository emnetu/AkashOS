//! One number with its reason: the value large, what it is, and what it comes from.

use akash_figures::{Part, Written};
use leptos::{either::Either, prelude::*};

use super::{
    breakable,
    plot::{Drawing, Plot, Words},
};

/// A number as it is set: digits large, and everything around them smaller.
#[derive(Debug, Clone, PartialEq)]
pub struct Figure {
    /// "At least" when something couldn't be counted, "About" for an estimate.
    pub lead: Option<&'static str>,
    pieces: Vec<(bool, String)>,
}

impl From<&Written> for Figure {
    fn from(written: &Written) -> Self {
        let pieces = written.parts.iter().map(|part| match part {
            Part::Digits(digits) => (true, digits.clone()),
            Part::Unit(unit) => (false, unit.clone()),
        });
        Self {
            lead: None,
            pieces: pieces.collect(),
        }
    }
}

impl IntoRender for Figure {
    type Output = AnyView;

    fn into_render(self) -> AnyView {
        let lead = self.lead.map(|lead| view! { <i>{lead} " "</i> });
        let pieces = self.pieces.into_iter().map(|(digits, piece)| match digits {
            true => piece.into_any(),
            false => view! { <i>{piece}</i> }.into_any(),
        });
        view! { <span class="figure">{lead} {pieces.collect_view()}</span> }.into_any()
    }
}

/// Something a number is made of, or that belongs to it.
#[derive(Debug, Clone, PartialEq)]
pub struct Fact {
    pub name: String,
    pub text: String,
    /// It isn't known, and the text says why.
    pub missing: bool,
}

/// How far a number has come. Both are shares of the width.
#[derive(Debug, Clone, PartialEq)]
pub struct Aim {
    pub value: f64,
    pub target: f64,
    /// "Goal: 40".
    pub text: String,
}

/// The value and its sentence are one heading, because neither says anything alone.
#[component]
pub fn Number(
    figure: Figure,
    says: String,
    /// What has to be said about it to be fair.
    more: Option<String>,
    #[prop(optional_no_strip)] aim: Option<Aim>,
    #[prop(optional)] lines: Vec<Fact>,
    /// It is the whole answer.
    main: bool,
) -> impl IntoView {
    let says = view! {
        {figure}
        " "
        <span class="says">{says}</span>
    };
    let says = if main {
        Either::Left(view! { <h1>{says}</h1> })
    } else {
        Either::Right(view! { <h3>{says}</h3> })
    };
    view! {
        <section class="part number">
            {says}
            {more.map(|more| view! { <p class="because">{more}</p> })}
            {aim.map(|aim| view! { <Track aim /> })}
            {(!lines.is_empty()).then(|| view! { <Facts lines /> })}
        </section>
    }
}

/// Solid up to the value, and a mark at what was aimed for.
#[component]
fn Track(aim: Aim) -> impl IntoView {
    const BASE: f64 = 14.0;
    let Aim {
        value,
        target,
        text,
    } = aim;
    let mut drawing = Drawing::default();
    drawing
        .rule((0.0, BASE), (1.0, BASE), "hair")
        .bar(0.0, value.max(0.004), BASE - 2.0, 4.0, "ink")
        .rule((target, BASE - 9.0), (target, BASE + 9.0), "stroke")
        .dot(value, BASE, 4.0, "ink");
    // Words at the end of a line would hang over it.
    let class = match target {
        near if near > 0.8 => "to",
        near if near < 0.2 => "from",
        _ => "",
    };
    let words = vec![Words::new(target, BASE + 14.0, class, text)];
    view! { <Plot height=48.0 under=drawing words /> }
}

/// What belongs to something, one line each.
#[component]
pub fn Facts(lines: Vec<Fact>) -> impl IntoView {
    let lines = lines.into_iter().map(|fact| {
        view! {
            <div class:missing=fact.missing>
                <dt>{breakable(&fact.name)}</dt>
                <dd>{fact.text}</dd>
            </div>
        }
    });
    view! { <dl class="lines">{lines.collect_view()}</dl> }
}
