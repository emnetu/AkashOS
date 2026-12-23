use akash_cards::{Known, check_view, fitting};
use akash_proto::*;

fn answer() -> ViewSpec {
    let run = Record::new("run-1", RecordKind::Run, "Sort the berths")
        .with(FieldName::State, Value::State(Mark::You))
        .without(FieldName::Until, "It is still at work.")
        .opens(Deed::ReviewRun {
            run: RunId("run-1".into()),
        });
    let step = Record::new("run-1.0", RecordKind::Step, "Read src/board.rs")
        .with(FieldName::When, Value::at(2_000))
        .of(&run.id);
    let evidence = Evidence {
        parts: vec![Part {
            shows: Shows::Lanes,
            says: None,
            about: Some("One grain is one thing an agent did".into()),
            rows: vec![run.id.clone()],
            fields: vec![FieldName::State],
            span: Some([1_000, 5_000]),
            instead_of: None,
        }],
        mentions: vec![Mention {
            words: "One agent".into(),
            record: run.id.clone(),
        }],
        records: vec![run, step],
        from: vec![Source {
            says: "1 step of 1 agent".into(),
            read_ms: 5_000,
        }],
    };
    ViewSpec {
        version: VIEW_VERSION,
        id: "answer-1".into(),
        request: "What did the agents do last night?".into(),
        title: "One agent worked. It needs you.".into(),
        summary: None,
        layout: Layout::Focus,
        cards: vec![],
        evidence: Some(Box::new(evidence)),
        followups: vec![],
        provenance: Provenance::Local,
        created_ms: 5_000,
    }
}

fn evidence(view: &mut ViewSpec) -> &mut Evidence {
    view.evidence.as_mut().unwrap()
}

#[test]
fn an_answer_with_evidence_needs_no_cards_and_arrives_as_it_was_sent() {
    let view = answer();
    assert_eq!(check_view(&view), Ok(()));
    let sent = serde_json::to_string(&view).unwrap();
    assert_eq!(serde_json::from_str::<ViewSpec>(&sent).unwrap(), view);
}

#[test]
fn whatever_an_answer_shows_has_to_be_in_its_records() {
    type Spoil = fn(&mut ViewSpec);
    let spoilt: [(&str, Spoil); 9] = [
        ("a row that isn't known", |view| {
            evidence(view).parts[0].rows[0] = RecordId("run-2".into());
        }),
        ("a grain of nothing", |view| {
            evidence(view).records[1].of = Some(RecordId("run-2".into()));
        }),
        ("a link the sentence doesn't have", |view| {
            view.title = "It needs you.".into();
        }),
        ("two records with one id", |view| {
            evidence(view).records[1].id = RecordId("run-1".into());
        }),
        ("no word on what was read", |view| {
            evidence(view).from.clear()
        }),
        ("an estimate beside its own limits", |view| {
            let step = &mut evidence(view).records[1];
            let value = Value::Number {
                value: 9.0,
                unit: Unit::Count,
                between: Some([1.0, 2.0]),
            };
            step.fields.insert(FieldName::Count, Field::Known(value));
        }),
        ("a record that does something", |view| {
            evidence(view).records[0].opens = Some(Deed::StopRun {
                run: RunId("run-1".into()),
            });
        }),
        ("text that turns around", |view| {
            evidence(view).records[1].name = "Read \u{202e}sr.draob".into();
        }),
        ("time that runs backwards", |view| {
            evidence(view).parts[0].span = Some([5_000, 1_000]);
        }),
    ];
    for (what, spoil) in spoilt {
        let mut view = answer();
        spoil(&mut view);
        assert!(check_view(&view).is_err(), "accepted {what}");
    }
}

#[test]
fn a_part_that_promises_more_than_is_known_becomes_a_table_and_says_so() {
    let mut view = answer();
    let evidence = evidence(&mut view);
    let whole = fitting(&evidence.parts[0], &Known::new(&evidence.records));
    assert_eq!(whole, evidence.parts[0]);

    evidence.records[1].fields.clear();
    let simpler = fitting(&evidence.parts[0], &Known::new(&evidence.records));
    assert_eq!(simpler.shows, Shows::Table);
    assert_eq!(simpler.instead_of, Some(Shows::Lanes));
    assert_eq!(simpler.rows, evidence.parts[0].rows);
}
