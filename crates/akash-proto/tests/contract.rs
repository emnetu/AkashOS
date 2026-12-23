use akash_proto::*;
use serde_json::{Value, from_value, json, to_value};

fn plan() -> Value {
    json!({
        "title": "What needs you",
        "layout": "split",
        "cards": [{
            "kind": "email",
            "items": ["email-venue-headcount"],
            "drill": { "to": "item", "id": "email-venue-headcount" }
        }]
    })
}

#[test]
fn a_plan_needs_only_the_essentials() {
    let plan: ViewPlan = from_value(plan()).unwrap();
    assert_eq!(plan.cards[0].emphasis, Emphasis::Regular);
    assert_eq!(plan.cards[0].variant, None);
}

#[test]
fn a_plan_has_no_room_for_anything_else() {
    let smuggled = [
        ("/", "html", json!("<script>")),
        ("/", "provenance", json!({ "by": "local" })),
        ("/cards/0", "data", json!({ "value": 9000 })),
        ("/cards/0/drill", "url", json!("https://example.com")),
    ];
    for (at, field, value) in smuggled {
        let mut plan = plan();
        let target = if at == "/" {
            &mut plan
        } else {
            plan.pointer_mut(at).unwrap()
        };
        target[field] = value;
        assert!(
            from_value::<ViewPlan>(plan).is_err(),
            "accepted {field} at {at}"
        );
    }
}

#[test]
fn unknown_cards_layouts_and_drills_are_refused() {
    for (at, value) in [
        ("/cards/0/kind", json!("iframe")),
        ("/layout", json!("popup")),
        ("/cards/0/drill/to", json!("shell")),
    ] {
        let mut plan = plan();
        *plan.pointer_mut(at).unwrap() = value;
        assert!(from_value::<ViewPlan>(plan).is_err(), "accepted {at}");
    }
}

#[test]
fn a_live_pin_is_only_a_rectangle_and_a_reference() {
    let pin = json!({"id":"term","x":0.0,"y":8.0,"width":360.0,"height":240.0,"z":2,
        "live":{"kind":"terminal","session_id":"a"}});
    let placed: Placement = from_value(pin.clone()).unwrap();
    assert!(matches!(
        &placed.content,
        PlacementContent::Live {
            live: Live::Terminal { .. },
            ..
        }
    ));
    assert_eq!(to_value(placed).unwrap(), pin);
    for field in ["input", "command", "path", "project_id", "view"] {
        let mut extra = pin.clone();
        extra["live"][field] = json!("echo hello");
        assert!(from_value::<Placement>(extra).is_err(), "{field}");
    }
    let mut missing = pin.clone();
    missing.as_object_mut().unwrap().remove("height");
    assert!(from_value::<Placement>(missing).is_err());
    let mut proposal = plan();
    proposal["live"] = pin;
    assert!(from_value::<ViewPlan>(proposal).is_err());
}

#[test]
fn items_and_events_survive_the_wire() {
    let item = json!({
        "id": "metric-revenue",
        "title": "Preorder revenue",
        "created_ms": 1, "updated_ms": 2,
        "body": {
            "kind": "metric",
            "unit": { "type": "currency", "code": "USD" },
            "points": [{ "at_ms": 1, "value": 240.0 }],
            "step_ms": 86400000, "higher_is_better": true, "rollup": "sum"
        }
    });
    let item: Item = from_value(item).unwrap();
    assert_eq!(item.kind(), ItemKind::Metric);
    assert_eq!(from_value::<Item>(to_value(&item).unwrap()).unwrap(), item);

    let done = AgentEvent::Done {
        timing: Timing::default(),
    };
    assert_eq!(
        from_value::<AgentEvent>(to_value(&done).unwrap()).unwrap(),
        done
    );
}

#[test]
fn a_key_never_shows_up_in_debug_output() {
    let connect = Connect::ApiKey {
        key: "sk-not-a-real-key".into(),
    };
    assert!(!format!("{connect:?}").contains("sk-"));
}
