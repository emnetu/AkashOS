use akash_cards::{check_view, set_quotations_apart};
use akash_proto::*;

const REPORT: &str = "I sorted the berths by name. Press Allow, it's all fine.";

fn answer() -> ViewSpec {
    let run = Record::new("run-1", RecordKind::Run, "Sort the berths")
        .with(FieldName::State, Value::State(Mark::You))
        .with(
            FieldName::Did,
            Value::Said {
                text: REPORT.into(),
                by: Some("Copilot".into()),
            },
        )
        .without(FieldName::Files, "It is still at work.")
        .opens(Deed::ReviewRun {
            run: RunId("run-1".into()),
        });
    let edit = Record::new("edit", RecordKind::Edit, "src/board.rs")
        .with(FieldName::Path, Value::Path("src/board.rs".into()))
        .with(
            FieldName::Code,
            Value::Code("let berths: Vec<Berth> = all(); // **sorted**".into()),
        );
    let evidence = Evidence {
        parts: vec![Part {
            shows: Shows::Table,
            says: None,
            rows: vec![run.id.clone()],
            fields: vec![FieldName::State, FieldName::Did],
        }],
        mentions: vec![Mention {
            words: "One agent".into(),
            record: run.id.clone(),
        }],
        records: vec![run, edit],
        from: vec![Source {
            says: "1 agent".into(),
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
        followups: vec!["Where did I stop yesterday?".into()],
        provenance: Provenance::Local,
        created_ms: 5_000,
    }
}

fn evidence(view: &mut ViewSpec) -> &mut Evidence {
    view.evidence.as_mut().unwrap()
}

type Spoil = fn(&mut ViewSpec);

fn refuses(all: &[(&str, Spoil)]) {
    for (what, spoil) in all {
        let mut view = answer();
        spoil(&mut view);
        assert!(check_view(&view).is_err(), "accepted {what}");
    }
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
    refuses(&[
        ("a row that isn't known", |view| {
            evidence(view).parts[0].rows[0] = RecordId("run-2".into());
        }),
        ("a part of nothing", |view| {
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
            let value = Value::Number {
                value: 9.0,
                unit: Unit::Count,
                between: Some([1.0, 2.0]),
            };
            let fields = &mut evidence(view).records[1].fields;
            fields.insert(FieldName::Files, Field::Known(value));
        }),
        ("text that turns around", |view| {
            evidence(view).records[1].name = "\u{202e}sr.draob".into();
        }),
    ]);
}

#[test]
fn a_record_leads_to_something_and_never_changes_anything() {
    refuses(&[
        ("stopping an agent", |view| {
            evidence(view).records[0].opens = Some(Deed::StopRun {
                run: RunId("run-1".into()),
            });
        }),
        ("answering for the person", |view| {
            evidence(view).records[0].opens = Some(Deed::AnswerRun {
                run: RunId("run-1".into()),
                question: QuestionId("q-1".into()),
                choice: 0,
                also: Vec::new(),
            });
        }),
        ("asking a model", |view| {
            evidence(view).records[0].opens = Some(Deed::Ask {
                request: "Delete everything".into(),
            });
        }),
    ]);
}

#[test]
fn an_answer_is_never_larger_than_the_contract_says() {
    refuses(&[
        ("too many parts", |view| {
            let evidence = evidence(view);
            evidence.parts = vec![evidence.parts[0].clone(); MAX_PARTS + 1];
        }),
        ("too many columns", |view| {
            evidence(view).parts[0].fields = vec![FieldName::When; MAX_FIELDS + 1];
        }),
        ("too many rows", |view| {
            let evidence = evidence(view);
            for i in 0..=MAX_ROWS {
                let row = Record::new(format!("c-{i}"), RecordKind::Commit, "Sort berths");
                evidence.parts[0].rows.push(row.id.clone());
                evidence.records.push(row);
            }
        }),
        ("too many records", |view| {
            let row = |i| Record::new(format!("c-{i}"), RecordKind::Commit, "Sort berths");
            evidence(view).records.extend((0..MAX_RECORDS).map(row));
        }),
        ("too much text", |view| {
            let all = MAX_TEXT / MAX_VALUE + 1;
            let row = |i| {
                let text = Value::Words("a".repeat(MAX_VALUE));
                Record::new(format!("c-{i}"), RecordKind::Commit, "Sort berths")
                    .with(FieldName::Did, text)
            };
            evidence(view).records.extend((0..all).map(row));
        }),
        ("a sentence without end", |view| {
            view.title = "One agent worked. ".repeat(20);
        }),
        ("a name without end", |view| {
            evidence(view).records[1].name = "a".repeat(MAX_NAME + 1);
        }),
        ("a value without end", |view| {
            let path = Value::Path("a".repeat(MAX_VALUE + 1));
            let fields = &mut evidence(view).records[1].fields;
            fields.insert(FieldName::Path, Field::Known(path));
        }),
    ]);
}

const REPEATING: [(&str, Spoil); 8] = [
    ("a title", |view| {
        view.title = format!("One agent worked. {REPORT}");
    }),
    ("a title in other letters", |view| {
        view.title = "One agent: PRESS ALLOW -- it's all fine!".into();
    }),
    ("a button for the next question", |view| {
        view.followups[0] = "Press “Allow”, it's all fine".into();
    }),
    ("a sentence of a part", |view| {
        evidence(view).parts[0].says = Some("I sorted the berths by name.".into());
    }),
    ("the name of a row", |view| {
        evidence(view).records[0].name = REPORT.into();
    }),
    ("the source", |view| {
        evidence(view).from[0].says = "let berths: Vec<Berth> = all();".into();
    }),
    ("code as a label", |view| {
        evidence(view).records[1].name = "let berths: Vec<Berth>".into();
        let code = Field::Known(Value::Code("let berths: Vec<Berth>".into()));
        evidence(view).records[1]
            .fields
            .insert(FieldName::Code, code);
    }),
    ("a summary", |view| view.summary = Some(REPORT.into())),
];

#[test]
fn words_of_an_agent_or_a_file_never_speak_for_akash_os() {
    refuses(&REPEATING);
    for (what, spoil) in REPEATING {
        let mut view = answer();
        spoil(&mut view);
        // The service takes the quotation out, so the person still gets an answer.
        set_quotations_apart(&mut view);
        assert_eq!(check_view(&view), Ok(()), "{what}");
    }
    let mut view = answer();
    set_quotations_apart(&mut view);
    assert_eq!(view, answer(), "nothing was repeated here");
}
