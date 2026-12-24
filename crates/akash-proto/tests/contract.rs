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
        ("/cards/0", "offer", json!({ "deed": { "do": "help" } })),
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
fn web_pins_keep_only_the_provider_and_resource_id() {
    for (address, reference, src, sandbox, referrer) in [
        (
            "https://www.youtube.com/watch?list=ignored&v=aB3-d_5FgH9&t=60",
            json!({"kind":"video","provider":"youtube","id":"aB3-d_5FgH9"}),
            "https://www.youtube-nocookie.com/embed/aB3-d_5FgH9",
            "allow-scripts allow-same-origin",
            "strict-origin",
        ),
        (
            "https://vimeo.com/123456789?autoplay=1",
            json!({"kind":"video","provider":"vimeo","id":"123456789"}),
            "https://player.vimeo.com/video/123456789?dnt=1",
            "allow-scripts allow-same-origin",
            "no-referrer",
        ),
        (
            "https://open.spotify.com/track/0123456789abcdefghijkl?si=ignored",
            json!({"kind":"web_page","provider":"spotify","id":"track:0123456789abcdefghijkl"}),
            "https://open.spotify.com/embed/track/0123456789abcdefghijkl",
            "allow-scripts allow-same-origin",
            "no-referrer",
        ),
    ] {
        let live = WebAddress::parse(address).unwrap().live().unwrap();
        assert_eq!(to_value(&live).unwrap(), reference);
        let saved: Live = from_value(reference).unwrap();
        let frame = saved.web_frame().unwrap();
        assert_eq!(frame.src, src);
        assert!(src.starts_with(&format!("{}/", frame.player.origin())));
        assert_eq!((frame.sandbox, frame.referrer_policy), (sandbox, referrer));
        assert_eq!(WebAddress::parse(src).unwrap().live(), Some(live));
    }
    let video = WebAddress::parse("https://youtu.be/aB3-d_5FgH9?si=ignored").unwrap();
    let short = WebAddress::parse("https://m.youtube.com/shorts/aB3-d_5FgH9").unwrap();
    assert_eq!(video.live().unwrap(), short.live().unwrap());
}

#[test]
fn an_address_is_not_permission_to_embed_it() {
    for text in [
        "javascript:void(0)",
        "data:text/html,hello",
        "file:///home",
        "//www.youtube.com/watch?v=aB3-d_5FgH9",
        "https:youtu.be/aB3-d_5FgH9?next=https://example.org",
        "https://example.org@www.youtube.com/watch?v=aB3-d_5FgH9",
        "https://www.you\ttube.com/watch?v=aB3-d_5FgH9",
        "https://example.org\\@www.youtube.com",
    ] {
        assert!(WebAddress::parse(text).is_err(), "{text}");
    }
    for text in [
        "https://www.youtube.com.example.org/watch?v=aB3-d_5FgH9",
        "http://youtu.be/aB3-d_5FgH9",
        "https://youtu.be:444/aB3-d_5FgH9",
        "https://youtu.be/aB3-d_5FgH9/extra",
        "https://www.youtube.com/watch?v=aB3-d_5FgH9&v=xxxxxxxxxxx",
        "https://www.youtube.com/watch?v=aB3-d_5FgH9%2F",
        "https://open.spotify.com/other/0123456789abcdefghijkl",
        "https://vimeo.com/1234/extra",
    ] {
        assert!(WebAddress::parse(text).unwrap().live().is_none(), "{text}");
    }
    let page = WebAddress::parse(" https://Site.Example:8080/notes?one=2#three ").unwrap();
    assert!(page.live().is_none());
    assert_eq!(page.site(), "site.example:8080");
    assert_eq!(page.href(), "https://site.example:8080/notes?one=2#three");
}

#[test]
fn a_saved_reference_cannot_choose_a_frame_url_or_policy() {
    for live in [
        json!({"kind":"video","provider":"other","id":"aB3-d_5FgH9"}),
        json!({"kind":"web_page","provider":"youtube","id":"aB3-d_5FgH9"}),
        json!({"kind":"video","provider":"youtube","id":"aB3-d_5FgH9","src":"https://example.org"}),
        json!({"kind":"video","provider":"youtube","id":"aB3-d_5FgH9","sandbox":""}),
        json!({"kind":"video","provider":"youtube","id":"aB3-d_5FgH/"}),
        json!({"kind":"video","provider":"vimeo","id":"123?autoplay=1"}),
        json!({"kind":"web_page","provider":"spotify","id":"track:0123456789abcdefghijk/"}),
        json!({"kind":"web_page","url":"https://example.org/"}),
    ] {
        assert!(from_value::<Live>(live.clone()).is_err(), "{live}");
    }
}

#[test]
fn a_dev_pin_is_only_an_exact_loopback_host_and_a_nonzero_port() {
    for (host, port) in [("localhost", 3000), ("127.0.0.1", 65535), ("localhost", 80)] {
        let url = format!("http://{host}:{port}");
        let live = WebAddress::parse(&url).unwrap().live().unwrap();
        let pin = json!({"kind":"dev_server","host":host,"port":port});
        assert_eq!(to_value(&live).unwrap(), pin);
        let Live::DevServer(server) = from_value::<Live>(pin).unwrap() else {
            panic!("not a dev server");
        };
        assert_eq!(server.url(), format!("{url}/"));
        assert_eq!(WebAddress::parse(&server.url()).unwrap().live(), Some(live));
        assert!(server.can_preview_on("http://127.0.0.1:7777"));
        for name in ["localhost", "127.0.0.1", "[::1]"] {
            assert!(!server.can_preview_on(&format!("http://{name}:{port}")));
        }
        assert!(!server.can_preview_on("null"));
        assert!(!server.can_preview_on("https://example.org"));
        if port == 80 {
            assert!(!server.can_preview_on("http://localhost"));
        }
    }
    for pin in [
        json!({"kind":"dev_server","host":"localhost","port":0}),
        json!({"kind":"dev_server","host":"127.0.0.1","port":65536}),
        json!({"kind":"dev_server","host":"localhost","port":"3000"}),
        json!({"kind":"dev_server","host":"localhost","port":3000,"path":"/other"}),
        json!({"kind":"dev_server","host":"localhost","port":3000,"open":true}),
        json!({"kind":"dev_server","host":"localhost.example.org","port":3000}),
    ] {
        assert!(from_value::<Live>(pin).is_err());
    }
}

#[test]
fn only_a_literal_http_root_is_a_dev_server() {
    for text in [
        "http://127.1:3000",
        "http://2130706433:3000",
        "http://local%68ost:3000",
        "http://localhost.:3000",
        "http://localhost.example.org:3000",
        "http://127.0.0.2:3000",
        "http://[::1]:3000",
        "http://0.0.0.0:3000",
        "http://localhost",
        "http://localhost:0",
        "http://localhost:3000/api",
        "http://localhost:3000/?action=open",
        "http://127.0.0.1:3000/#enter",
        "https://localhost:3000",
    ] {
        assert!(WebAddress::parse(text).unwrap().live().is_none(), "{text}");
    }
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
        memory: None,
    };
    assert_eq!(
        from_value::<AgentEvent>(to_value(&done).unwrap()).unwrap(),
        done
    );
}

#[test]
fn only_an_explicit_empty_needs_check_marks_the_evidence() {
    let old = from_value::<Evidence>(json!({})).unwrap();
    assert!(!old.no_needs);
    assert_eq!(to_value(old).unwrap(), json!({}));
    let wire = json!({"no_needs": true});
    let empty = from_value::<Evidence>(wire.clone()).unwrap();
    assert!(empty.no_needs);
    assert_eq!(to_value(empty).unwrap(), wire);
}

#[test]
fn a_notice_without_a_next_step_keeps_its_wire_format() {
    let mut wire = json!({
        "reason": "nothing_found", "title": "Nothing found in your mail",
        "detail": "", "can_compose_locally": false,
    });
    let notice: Notice = from_value(wire.clone()).unwrap();
    assert_eq!(notice.next, None);
    assert_eq!(to_value(notice).unwrap(), wire);

    wire["next"] = json!({
        "label": "Look in files", "effect": "Search project files", "way_back": true,
        "deed": { "do": "find", "words": "zebra crossing" },
    });
    let notice: Notice = from_value(wire.clone()).unwrap();
    assert!(matches!(
        notice.next.as_deref().map(|offer| &offer.deed),
        Some(Deed::Find { project: None, words }) if words == "zebra crossing"
    ));
    assert_eq!(to_value(notice).unwrap(), wire);
}

#[test]
fn a_key_never_shows_up_in_debug_output() {
    let connect = Connect::ApiKey {
        key: "sk-not-a-real-key".into(),
    };
    assert!(!format!("{connect:?}").contains("sk-"));
}

#[test]
fn a_deed_says_exactly_what_it_does() {
    let dark: Deed = from_value(json!({
        "do": "set",
        "to": { "setting": "appearance", "value": "dark" },
        "was": { "setting": "appearance", "value": "auto" },
    }))
    .unwrap();
    assert_eq!(
        dark,
        Deed::Set {
            to: Setting::Appearance(Appearance::Dark),
            was: Setting::Appearance(Appearance::Auto),
        }
    );
    for unclear in [
        json!({ "do": "open_terminal", "project": "p", "command": "rm -rf ." }),
        json!({ "do": "prepare_run", "task": "tidy up", "start": true }),
        json!({ "do": "run", "command": "ls" }),
        // Whether the commits go back too, and what the person knew when they said so.
        json!({ "do": "go_back", "project": "p", "to": "v", "seen": "now" }),
        json!({ "do": "go_back", "project": "p", "to": "v", "scope": "files" }),
    ] {
        assert!(from_value::<Deed>(unclear.clone()).is_err(), "{unclear}");
    }
}

#[test]
fn the_history_says_who_did_what_and_whether_it_can_be_undone() {
    let deleted = json!({
        "kind": "change",
        "seq": 7,
        "at_ms": 1,
        "by": { "who": "agent", "run": "run-1" },
        "sentence": "Deleted Lease draft",
        "name": "Lease draft",
        "target": { "what": "item", "id": "file-lease", "kind": "file" },
        "can_undo": true,
        "since": null,
        "removed": true,
        "undoes": null,
        "bin_until_ms": 2,
    });
    let HistoryEntry::Change(change) = from_value(deleted.clone()).unwrap();
    assert_eq!(change.by.who(), Who::Agent);
    assert_eq!(to_value(HistoryEntry::Change(change)).unwrap(), deleted);

    for since in [
        json!({ "what": "undone", "at_ms": 3, "by": 9 }),
        json!({ "what": "undone", "at_ms": 3, "by": null }),
        json!({ "what": "changed", "at_ms": 3, "removed": true }),
        json!({ "what": "changed", "at_ms": null, "removed": false }),
    ] {
        let read: Since = from_value(since.clone()).unwrap();
        assert_eq!(to_value(read).unwrap(), since);
    }

    for (by, who) in [
        (Actor::Person, "person"),
        (Actor::Terminal, "terminal"),
        (Actor::AkashOs, "akash_os"),
    ] {
        assert_eq!(to_value(by.who()).unwrap(), who);
        assert_eq!(to_value(by).unwrap(), json!({ "who": who }));
    }
}

#[test]
fn who_answers_has_no_history() {
    for left_out in ["provider", "onboarded", "chatgpt_plan_seen"] {
        assert!(
            from_value::<RecordedSetting>(left_out.into()).is_err(),
            "{left_out}"
        );
    }
}

#[test]
fn a_refused_undo_shows_both_versions() {
    let refused = UndoOutcome::ChangedSince {
        now: Some(HistoryVersion::Settings {
            settings: Settings::default(),
        }),
        before: None,
    };
    let sent = to_value(&refused).unwrap();
    assert_eq!(sent["outcome"], "changed_since");
    assert_eq!(sent["now"]["what"], "settings");
    assert_eq!(sent["before"], Value::Null);
    assert_eq!(from_value::<UndoOutcome>(sent).unwrap(), refused);
}
