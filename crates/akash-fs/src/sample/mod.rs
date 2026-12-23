//! The small invented life AkashOS ships with, planted from `seed/world`.

#[cfg(test)]
mod tests;
mod today;

pub(crate) use today::Today;

use akash_proto::Item;
use serde_json::{Map, Value, json};

use crate::media::picture;

const FILES: [&str; 7] = [
    include_str!("../../seed/world/emails.json"),
    include_str!("../../seed/world/metrics.json"),
    include_str!("../../seed/world/media.json"),
    include_str!("../../seed/world/todos.json"),
    include_str!("../../seed/world/files.json"),
    include_str!("../../seed/world/notes.json"),
    include_str!("../../seed/world/events.json"),
];

pub(crate) fn world(today: &Today) -> Vec<Item> {
    FILES
        .iter()
        .flat_map(|file| {
            serde_json::from_str::<Vec<Value>>(file).expect("checked by tests/world.rs")
        })
        .map(|entry| plant(entry, today))
        .collect()
}

fn plant(entry: Value, today: &Today) -> Item {
    let mut entry = times(entry, today);
    entry["sample"] = true.into();
    let body = entry["body"].as_object_mut().expect("an item has a body");
    if let Some(Value::Array(daily)) = body.remove("daily") {
        let first = 1 - daily.len() as i64;
        let points = (first..)
            .zip(daily)
            .map(|(day, value)| json!({ "at_ms": today.at(day, 0, 0), "value": value }));
        body.insert("points".into(), points.collect());
        body.insert("step_ms".into(), today::DAY.into());
    }
    if let Some(file) = body.get("blob").and_then(Value::as_str).and_then(picture) {
        body.insert("width".into(), file.width.into());
        body.insert("height".into(), file.height.into());
        body.insert("palette".into(), json!(file.palette));
    }
    serde_json::from_value(entry).expect("checked by tests/world.rs")
}

fn times(value: Value, today: &Today) -> Value {
    match value {
        Value::Array(list) => list.into_iter().map(|v| times(v, today)).collect(),
        Value::Object(fields) => {
            let mut out = Map::new();
            for (name, field) in fields {
                if let (Some(day), Some(time)) = (field["day"].as_i64(), field["time"].as_str()) {
                    let (hour, minute) = time.split_once(':').expect("HH:MM");
                    let (hour, minute) = (hour.parse().expect("HH"), minute.parse().expect("MM"));
                    let past = matches!(name.as_str(), "created" | "updated" | "sent");
                    let ms = if past {
                        today.past(day, hour, minute)
                    } else {
                        today.at(day, hour, minute)
                    };
                    out.insert(name + "_ms", ms.into());
                } else {
                    out.insert(name, times(field, today));
                }
            }
            out.into()
        }
        other => other,
    }
}
