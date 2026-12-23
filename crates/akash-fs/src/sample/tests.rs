//! That the sample world is placed correctly around someone's day. What it says is
//! checked in `tests/world.rs`.

use akash_proto::{Item, ItemBody};

use super::{
    today::{DAY, HOUR, MINUTE, Today},
    world,
};
use crate::media::picture;

const OFFSET_MIN: i32 = -480;
/// The start of a day for someone eight hours behind UTC.
const MIDNIGHT: i64 = 20_521 * DAY + 8 * HOUR;

fn find<'a>(items: &'a [Item], id: &str) -> &'a Item {
    let found = items.iter().find(|item| item.id.as_str() == id);
    found.unwrap_or_else(|| panic!("{id} is in the sample world"))
}

#[test]
fn everything_lands_on_its_day_and_nothing_past_is_in_the_future() {
    for time in [5 * MINUTE, 15 * HOUR] {
        let now = MIDNIGHT + time;
        let items = world(&Today::new(now, OFFSET_MIN));
        for item in &items {
            assert!(item.sample, "{}", item.id);
            assert!(item.created_ms <= item.updated_ms, "{}", item.id);
            assert!(item.updated_ms <= now, "{} is in the past", item.id);
        }
        let ItemBody::Event(launch) = &find(&items, "event-moth-launch").body else {
            panic!("the launch is an event");
        };
        assert_eq!(
            launch.start_ms - MIDNIGHT,
            9 * DAY + 18 * HOUR + 30 * MINUTE
        );
        let ItemBody::Metric(preorders) = &find(&items, "metric-preorders").body else {
            panic!("preorders are a metric");
        };
        assert_eq!((preorders.points.len(), preorders.step_ms), (90, DAY));
        assert_eq!(preorders.points[0].at_ms, MIDNIGHT - 89 * DAY);
        assert_eq!(preorders.points[89].at_ms, MIDNIGHT);
    }
}

#[test]
fn every_picture_is_bundled_and_described_by_its_own_file() {
    let items = world(&Today::new(MIDNIGHT, OFFSET_MIN));
    let mut media = 0;
    for item in &items {
        let shown = match &item.body {
            ItemBody::Media(shown) => {
                media += 1;
                let file = picture(&shown.blob).unwrap();
                assert_eq!((shown.width, shown.height), (file.width, file.height));
                assert!(!shown.palette.is_empty());
                Some(&shown.blob)
            }
            ItemBody::File(file) => file.cover.as_ref(),
            _ => None,
        };
        assert!(
            shown.is_none_or(|name| picture(name).is_some()),
            "{}",
            item.id
        );
    }
    assert_eq!(media, 18);
}
