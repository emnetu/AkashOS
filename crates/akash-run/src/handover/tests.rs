use serde_json::{Value, json};

use super::*;
use crate::store::{Change, Side};

fn changed(path: &str, start: Option<&str>, agent: Option<&str>) -> (String, Versions) {
    let side =
        |text: Option<&str>| text.map_or(Side::Missing, |text| Side::of(text.as_bytes(), false));
    let data = |text: Option<&str>| text.map(|text| text.as_bytes().to_vec());
    let change = Change {
        start: side(start),
        agent: side(agent),
    };
    let (start, agent) = (data(start), data(agent));
    let versions = Versions {
        change,
        start,
        agent,
    };
    (path.into(), versions)
}

/// Place 1 and 2 are in one file, 3 and 4 in a folder of their own.
fn four() -> Places {
    let hours: Vec<String> = (1..=20).map(|n| format!("line {n}\n")).collect();
    let start = hours.concat();
    let agent = start.replace("line 2\n", "second\n") + "last\n";
    Places::new(vec![
        changed("hours.toml", Some(&start), Some(&agent)),
        changed("signs/door.md", None, Some("Open.\n")),
        changed("signs/old.md", Some("Closed.\n"), None),
    ])
}

fn sentence(more: Value) -> Value {
    let mut sentence = json!({ "says": "It opens at nine." });
    let more = more.as_object().unwrap().clone();
    sentence.as_object_mut().unwrap().extend(more);
    sentence
}

fn hand_over(places: &Places, sentences: Value) -> std::result::Result<Handed, String> {
    let sentences = serde_json::from_value(sentences).unwrap();
    places.hand_over(sentences, Vec::new())
}

#[test]
fn the_list_shows_every_place_with_its_number() {
    let list = four().list();
    let (_, places) = list.split_once("\n\n").unwrap();
    let expected = "\
1. hours.toml, line 2
- line 2
+ second

2. hours.toml, line 21
+ last

3. signs/door.md, a new file
+ Open.

4. signs/old.md, deleted
- Closed.
";
    assert_eq!(places, expected);

    let wide = format!("{}\n", "wide ".repeat(70)).repeat(9);
    let many = |n: usize| changed(&format!("{n:03}.md"), None, Some(&wide));
    let many = Places::new((0..200).map(many).collect());
    let list = many.list();
    assert!(list.len() < 2 * LIST_BYTES, "{}", list.len());
    assert!(list.contains("+ … 6 lines more"), "{list}");
    assert!(list.ends_with("\n200. 199.md\n"), "{list}");

    let far_apart = |mark: &str| {
        let line = |n: usize| match n % 10 {
            0 => format!("{mark} {n}\n"),
            _ => format!("{n}\n"),
        };
        (0..20_000).map(line).collect::<String>()
    };
    let (before, after) = (far_apart("before"), far_apart("after"));
    let one = Places::new(vec![changed("big.txt", Some(&before), Some(&after))]);
    let list = one.list();
    assert!(list.len() < 2 * LIST_BYTES, "{}", list.len());
    assert!(list.ends_with("to 2000. big.txt\n"), "{list}");
}

#[test]
fn sentences_name_places_and_belong_together_when_they_share_one() {
    let handed = hand_over(
        &four(),
        json!([
            sentence(json!({ "places": [2, 1, 2], "was": " It opened at seven. " })),
            sentence(json!({ "files": ["./signs/door.md"], "needs": [1] })),
            sentence(json!({ "places": [2] })),
        ]),
    );
    let handed = handed.unwrap();
    let blocks: Vec<_> = handed.sentences.iter().map(|s| s.blocks.clone()).collect();
    assert_eq!(blocks, [vec![0, 1], vec![2], vec![1]]);
    let needs: Vec<_> = handed.sentences.iter().map(|s| s.needs.clone()).collect();
    assert_eq!(needs, [vec![2], vec![0, 2], vec![0]]);
    assert_eq!(handed.unsaid(4), [3]);
    assert_eq!(
        handed.sentences[0].was.as_ref().unwrap().0,
        "It opened at seven."
    );
    assert_eq!(handed.sentences[1].was, None);
    assert_eq!(
        because(&handed, 2, 4),
        "It changed 2 files in its copy. Your project is untouched. \
         Its report leaves out 1 of its 4 changes."
    );

    let folder = hand_over(&four(), json!([sentence(json!({ "files": ["signs/"] }))]));
    assert_eq!(folder.unwrap().sentences[0].blocks, [2, 3]);
    assert!(hand_over(&four(), json!([])).unwrap().sentences.is_empty());
}

#[test]
fn what_an_agent_says_has_to_fit_what_it_changed() {
    let long = "a".repeat(SENTENCE + 1);
    for (sentences, why) in [
        (json!([sentence(json!({ "places": [5] }))]), "names place 5"),
        (json!([sentence(json!({ "places": [0] }))]), "names place 0"),
        (
            json!([sentence(json!({ "files": ["sign"] }))]),
            "changed nothing there",
        ),
        (
            json!([sentence(json!({ "files": ["/"] }))]),
            "changed nothing there",
        ),
        (json!([sentence(json!({}))]), "names no place"),
        (
            json!([sentence(json!({ "places": [1], "needs": [1] }))]),
            "no other sentence",
        ),
        (json!([{ "says": " ", "places": [1] }]), "is empty"),
        (json!([{ "says": long, "places": [1] }]), "is too long"),
    ] {
        let refused = hand_over(&four(), sentences.clone()).unwrap_err();
        assert!(refused.contains(why), "{sentences}: {refused}");
    }

    let nothing = Places::new(Vec::new());
    let refused = hand_over(&nothing, json!([sentence(json!({ "places": [1] }))]));
    assert!(refused.unwrap_err().contains("You changed nothing"));
    let open = serde_json::from_value(json!([{ "says": "The sign", "why": "" }])).unwrap();
    let refused = nothing.hand_over(Vec::new(), open);
    assert!(refused.unwrap_err().contains("why"));
}

#[test]
fn what_was_said_counts_only_for_the_same_places() {
    let (start, agent) = (Some("a\nb\n"), Some("a\nc\n"));
    let of = |start, agent| Places::new(vec![changed("a.md", start, agent)]).digest;
    assert_eq!(of(start, agent), of(start, agent));
    assert_ne!(of(start, agent), of(start, Some("a\nd\n")));
    assert_ne!(of(start, agent), of(Some("a\nd\n"), agent));
}
