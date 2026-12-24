use akash_proto::{CardKind, Emphasis, Item, ItemBody, Metric, Point, Rollup, Unit};

use super::{
    days::{Drawn, draw},
    *,
};

const DAY: i64 = 86_400_000;
/// Tuesday 3 February 2026.
const TODAY: i64 = 1_770_076_800_000;

/// The only number of an answer. Its last value is from today, and `None` is a day that
/// nobody recorded.
fn asked(rollup: Rollup, days: u16, values: &[Option<f64>], said: Option<&str>) -> Asked {
    let first = 1 - values.len() as i64;
    let points = values.iter().zip(first..).filter_map(|(value, day)| {
        Some(Point {
            at_ms: TODAY + day * DAY,
            value: (*value)?,
        })
    });
    let metric = Metric {
        unit: Unit::Count,
        points: points.collect(),
        step_ms: DAY,
        goal: None,
        higher_is_better: true,
        rollup,
        story: None,
    };
    let card = Card {
        id: "lamps".into(),
        kind: CardKind::Metric,
        variant: "stat".into(),
        emphasis: Emphasis::default(),
        title: None,
        note: None,
        items: vec![Item {
            id: "lamps".into(),
            title: "Lamps sold".into(),
            created_ms: 0,
            updated_ms: 0,
            tags: Vec::new(),
            links: Vec::new(),
            sample: true,
            body: ItemBody::Metric(metric),
        }],
        window_days: Some(days),
        window_ended_days_ago: None,
        window_against: None,
        drill: None,
    };
    let around = Around {
        made_ms: TODAY + 10 * 3_600_000,
        alone: true,
        title: String::new(),
        said: said.map(str::to_owned),
        heard: String::new(),
        compared: true,
    };
    Asked::of(&card, &around, 0).remove(0)
}

fn drawn(asked: &Asked) -> Drawn {
    draw(asked, "stat").expect("there are days to draw")
}

/// The line over the picture.
fn over(asked: &Asked) -> String {
    let reading = asked.reading().expect("there are numbers");
    about(asked, &reading, &drawn(asked))
}

fn said(asked: &Asked) -> (String, String) {
    let (heading, rest) = sentence(asked);
    let plain = |text: String| text.replace('\u{a0}', " ");
    (plain(heading), plain(rest.unwrap_or_default()))
}

const TEN: [Option<f64>; 14] = [Some(10.0); 14];

#[test]
fn each_change_names_only_the_part_it_compares() {
    let values = [
        17., 55., 31., 26., 23., 26., 27., 7., 9., 35., 37., 36., 42., 45.,
    ]
    .map(Some);
    let week = asked(Rollup::Sum, 7, &values, None).reading().unwrap();
    assert_eq!(week.value, 211.);
    assert_eq!(
        together::moved(&week),
        ("down 7%".into(), Some("over 6 finished days".into()))
    );

    let label = |rollup, unit, days, values: &[Option<f64>]| {
        let mut one = asked(rollup, days, values, None);
        one.metric.unit = unit;
        together::moved(&one.reading().unwrap())
    };
    let hours = label(Rollup::Mean, Unit::Hours, 7, &TEN);
    assert_eq!(hours, ("level".into(), Some("over 6 finished days".into())));
    assert_eq!(
        label(Rollup::Sum, Unit::Count, 2, &TEN).1.as_deref(),
        Some("over 1 finished day")
    );
    assert_eq!(
        label(Rollup::Sum, Unit::Count, 1, &TEN),
        ("too early".into(), None)
    );
    assert_eq!(label(Rollup::Last, Unit::Count, 7, &TEN).1, None);
    assert_eq!(label(Rollup::Mean, Unit::Percent, 7, &TEN).1, None);
    // A missing pair shortens a rate comparison without excluding today.
    let mut gap = TEN;
    gap[2] = None;
    assert_eq!(
        label(Rollup::Mean, Unit::Percent, 7, &gap).1.as_deref(),
        Some("over 6 days")
    );
    assert_eq!(
        label(Rollup::Sum, Unit::Count, 7, &gap).1.as_deref(),
        Some("over 5 finished days")
    );
}

#[test]
fn the_headline_always_has_the_figure_or_the_next_sentence_does() {
    let heading = |words| said(&asked(Rollup::Sum, 7, &TEN, words));
    let (own, _) = heading(None);
    assert_eq!(own, "Lamps sold: 70 in the last 7 days.");
    let (own, rest) = heading(Some("70 lamps so far. A quiet week."));
    assert_eq!((&*own, &*rest), ("70 lamps so far.", "A quiet week."));
    let (own, rest) = heading(Some("A quiet week."));
    assert_eq!(own, "A quiet week.");
    assert!(rest.starts_with("70 Lamps sold in the last"), "{rest}");
}

#[test]
fn things_are_grains_only_if_each_of_them_has_room() {
    let grains = |value: f64| {
        let drawn = drawn(&asked(Rollup::Sum, 7, &[Some(value); 7], None));
        matches!(drawn.picture.form, Form::Piles { .. })
    };
    assert!(grains(40.0));
    assert!(!grains(1_400.0), "too many to see one of them");
    assert!(!grains(10.5), "half a lamp is no grain");
}

#[test]
fn labels_above_a_pile_stay_inside_the_plot_at_both_widths() {
    // Only the last six days of a quarter are on record. The first pile holds 12 of 39.
    let values = [12., 9., 5., 4., 4., 5.].map(Some);
    let asked = asked(Rollup::Sum, 92, &values, None);
    let picture = drawn(&asked).picture;
    let Form::Piles { wide, narrow, each } = picture.form else {
        panic!("each preorder has a grain");
    };
    assert!(over(&asked).contains("The most was 12"));
    assert_eq!(picture.told[0].text, "12");
    assert_eq!(picture.told[1].text, "5");
    for label in &picture.told {
        let day = &picture.days[label.at];
        for (row, lift) in [wide, narrow].into_iter().zip(label.over.unwrap()) {
            // The window puts the label one whole row above the pile.
            let bottom = picture.base - (day.value + f64::from(row)) * each - lift;
            assert!(bottom >= 24., "{} has only {bottom}px", label.text);
        }
    }
}

#[test]
fn a_day_nobody_recorded_is_not_a_day_with_nothing() {
    let mut values = TEN;
    values[9] = None;
    values[11] = Some(0.0);
    let asked = asked(Rollup::Sum, 7, &values, None);
    let days = drawn(&asked).picture.days;
    let missing: Vec<bool> = days.iter().map(|day| day.missing).collect();
    assert_eq!(missing, [false, false, true, false, false, false, false]);
    assert!(days[2].says.ends_with("nothing was recorded"));
    assert!(days[4].says.ends_with(": 0"), "{}", days[4].says);
    let over = over(&asked);
    assert!(over.starts_with("Nothing was recorded on one"), "{over}");
}

#[test]
fn one_day_stands_beside_the_six_before() {
    let days = drawn(&asked(Rollup::Sum, 1, &TEN, None)).picture.days;
    let main: Vec<usize> = (0..days.len()).filter(|at| days[*at].main).collect();
    assert_eq!((days.len(), main), (7, vec![6]));
}

#[test]
fn the_newest_value_keeps_clear_of_the_days_beside_it() {
    let mut values = [Some(1_000.0); 30];
    (values[8], values[28], values[29]) = (Some(5_000.0), Some(3_000.0), Some(2_000.0));
    let picture = drawn(&asked(Rollup::Last, 30, &values, None)).picture;
    let newest = &picture.told[1];
    let [wide, _] = newest.over.expect("there is no room below");
    assert_eq!((picture.told[0].at, newest.at), (8, 29));
    assert!(picture.days[29].y - wide <= picture.days[28].y);

    values[28] = Some(6_000.0);
    let told = drawn(&asked(Rollup::Last, 30, &values, None)).picture.told;
    assert_eq!(told.len(), 1, "the highest stands where it would be");
}

#[test]
fn a_figure_in_the_headline_is_not_said_again() {
    let mut values = [Some(1_500.0); 30];
    (values[8], values[20]) = (Some(2_790.0), Some(1_200.0));
    let over = |said| over(&asked(Rollup::Sum, 30, &values, said));
    assert!(over(None).starts_with("The most was 2,790, on "));
    let told = over(Some("The best day had 2,790 lamps."));
    assert!(told.starts_with("The least was 1,200, on "), "{told}");
}
