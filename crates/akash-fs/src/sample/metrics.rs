use akash_proto::{ItemBody, Metric, Point, Rollup, Unit};

use super::{
    Draft,
    today::{DAY, Today},
};

const DAYS: i64 = 90;
const PRICE: f64 = 240.0;

/// Preorders for the last days, ending today. The first is the evening *Slow Objects*
/// linked to the lamp, the dip is the two days checkout was broken.
const SINCE_THE_LINK: [u32; 13] = [58, 31, 24, 22, 24, 26, 9, 7, 34, 33, 36, 39, 41];
const HOURS_SLEPT: [f64; 11] = [7.2, 7.0, 7.1, 6.8, 6.7, 6.8, 6.5, 6.3, 6.4, 6.0, 5.8];
/// Monday first.
const HOURS_OF_FOCUS: [f64; 7] = [1.4, 3.9, 5.1, 4.8, 3.6, 2.6, 2.2];

pub(super) const LINK_DAY: i64 = 1 - SINCE_THE_LINK.len() as i64;

pub(super) fn preorders_on(day: i64) -> u32 {
    match SINCE_THE_LINK.get((day - LINK_DAY) as usize) {
        Some(count) if day >= LINK_DAY => *count,
        _ => {
            let climb = (day + DAYS) as f64 / (DAYS + LINK_DAY) as f64;
            (2.1 + 2.6 * climb + 1.1 * wobble(day, 1)).round() as u32
        }
    }
}

pub(super) fn preorders_until(day: i64) -> u32 {
    (1 - DAYS..=day).map(preorders_on).sum()
}

/// Percent of visits that end in a preorder.
fn conversion_wanted(day: i64) -> f64 {
    match day {
        -6 => 0.88,
        -5 => 0.66,
        LINK_DAY => 2.35,
        _ if day > LINK_DAY => 3.0 + 0.035 * (day - LINK_DAY) as f64 + 0.08 * wobble(day, 2),
        _ => 2.45 + 0.12 * wobble(day, 2),
    }
}

fn visits_on(day: i64) -> f64 {
    (f64::from(preorders_on(day)) * 100.0 / conversion_wanted(day)).round()
}

pub(super) fn all(today: &Today) -> Vec<Draft> {
    let metric = |id: &str, title: &str, value: &dyn Fn(i64) -> f64, metric: Metric| {
        let points = (1 - DAYS..=0).map(|day| Point {
            at_ms: today.at(day, 0, 0),
            value: value(day),
        });
        let body = ItemBody::Metric(Metric {
            points: points.collect(),
            ..metric
        });
        Draft::new(id, title, today.at(1 - DAYS, 0, 0), body).updated(today.past(0, 6, 0))
    };
    let of = |unit: Unit, rollup: Rollup, goal: Option<f64>, story: &str| Metric {
        unit,
        points: Vec::new(),
        step_ms: DAY,
        goal,
        higher_is_better: true,
        rollup,
        story: Some(story.into()),
    };

    let mut readers = 1_180.0;
    let subscribers: Vec<f64> = (1 - DAYS..=0)
        .map(|day| {
            readers += (14.0 + 4.0 * wobble(day, 3)).round();
            readers += if day == LINK_DAY { 38.0 } else { 0.0 };
            readers
        })
        .collect();

    vec![
        metric(
            "metric-preorders",
            "Moth preorders",
            &|day| preorders_on(day).into(),
            of(
                Unit::Count,
                Rollup::Sum,
                None,
                "Climbing. The biggest day came when Slow Objects linked to the lamp.",
            ),
        )
        .tags(&["moth", "sales"])
        .mentions(&["file-preorder-list", "email-saoirse-link"]),
        metric(
            "metric-revenue",
            "Preorder revenue",
            &|day| f64::from(preorders_on(day)) * PRICE,
            of(
                Unit::Currency { code: "USD".into() },
                Rollup::Sum,
                None,
                "Follows preorders exactly, at 240 dollars a lamp.",
            ),
        )
        .tags(&["moth", "sales", "money"])
        .about(&["metric-preorders"])
        .mentions(&["note-pricing"]),
        metric(
            "metric-visits",
            "Site visits",
            &visits_on,
            of(
                Unit::Count,
                Rollup::Sum,
                None,
                "Jumped when Slow Objects linked to the lamp and settled higher than before.",
            ),
        )
        .tags(&["website"])
        .mentions(&["email-saoirse-link"]),
        metric(
            "metric-conversion",
            "Visit to preorder",
            &|day| rounded(f64::from(preorders_on(day)) * 100.0 / visits_on(day), 2),
            of(
                Unit::Percent,
                Rollup::Mean,
                None,
                "Fell for two days while checkout was broken, then came back stronger.",
            ),
        )
        .tags(&["website", "checkout", "conversion"])
        .mentions(&["note-checkout", "email-checkout-fixed"]),
        metric(
            "metric-subscribers",
            "Newsletter readers",
            &|day| subscribers[(day + DAYS - 1) as usize],
            of(
                Unit::Count,
                Rollup::Last,
                None,
                "About a hundred new readers a week, every week.",
            ),
        )
        .tags(&["newsletter", "subscribers"]),
        metric(
            "metric-sleep",
            "Sleep",
            &|day| match HOURS_SLEPT.get((day + 10) as usize) {
                Some(hours) if day >= -10 => *hours,
                _ => rounded(7.45 + 0.4 * wobble(day, 4), 1),
            },
            of(
                Unit::Hours,
                Rollup::Mean,
                Some(7.5),
                "Slipping for ten days as the launch gets closer.",
            ),
        )
        .tags(&["health"]),
        metric(
            "metric-focus",
            "Focus time",
            &|day| {
                let usual = HOURS_OF_FOCUS[today.weekday(day) as usize];
                rounded(usual + 0.4 * wobble(day, 5), 1)
            },
            of(
                Unit::Hours,
                Rollup::Mean,
                Some(4.0),
                "Best in the middle of the week. Mondays go to meetings.",
            ),
        )
        .tags(&["health", "deep work"]),
        metric(
            "metric-rating",
            "Owner rating",
            &|day| rounded(4.8 + 0.05 * wobble(day, 6), 2),
            of(
                Unit::Rating { out_of: 5 },
                Rollup::Mean,
                None,
                "Holding near 4.8 from the people who already live with a Moth.",
            ),
        )
        .tags(&["moth", "reviews"])
        .mentions(&["email-owner-seven"]),
    ]
}

/// A repeatable stand-in for the unevenness of real days, from -1 to 1.
fn wobble(day: i64, series: u64) -> f64 {
    let mut n = (day as u64).wrapping_add(series.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (n ^ (n >> 31)) as f64 / u64::MAX as f64 * 2.0 - 1.0
}

fn rounded(value: f64, digits: i32) -> f64 {
    let scale = 10f64.powi(digits);
    (value * scale).round() / scale
}
