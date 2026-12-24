use akash_cards::{as_it_stands, check_view, set_quotations_apart};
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
        no_needs: false,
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
        reply: vec![],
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
        words: None,
        provenance: Provenance::Local,
        created_ms: 5_000,
    }
}

fn evidence(view: &mut ViewSpec) -> &mut Evidence {
    view.evidence.as_mut().unwrap()
}

type Spoil = fn(&mut ViewSpec);

fn refuses(all: &[(&str, Spoil)]) {
    refuses_of(answer, all);
}

fn refuses_of(one: fn() -> ViewSpec, all: &[(&str, Spoil)]) {
    for (what, spoil) in all {
        let mut view = one();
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

fn lines(view: &mut ViewSpec, from: u32, lines: &[&str]) {
    let lines = lines.iter().map(|line| (*line).into()).collect();
    let lines = Field::Known(Value::Lines { from, lines });
    let fields = &mut evidence(view).records[1].fields;
    fields.insert(FieldName::Code, lines);
}

#[test]
fn lines_of_a_file_stand_as_they_do_there_and_hide_nothing() {
    let mut view = answer();
    let hidden = as_it_stands("\tif late\u{202e} {  ", MAX_VALUE);
    assert_eq!(hidden, "\tif lateU+202E {");
    lines(&mut view, 7, &["}", "", &hidden, "\t\treturn;", "\t}"]);
    assert_eq!(check_view(&view), Ok(()));
    let long = as_it_stands(&"ä".repeat(MAX_VALUE), MAX_VALUE - 1);
    assert_eq!(long.chars().count(), MAX_VALUE);
    refuses(&[
        ("a line that turns around", |view| {
            lines(view, 7, &["if late\u{202e} {"])
        }),
        ("two lines as one", |view| lines(view, 7, &["a\nb"])),
        ("too many", |view| lines(view, 7, &["a"; MAX_LINES + 1])),
        ("nothing to see", |view| lines(view, 7, &["", " "])),
        ("lines before the first", |view| lines(view, 0, &["a"])),
    ]);
}

const REPEATING: [(&str, Spoil); 9] = [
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
    ("a comment that goes on in the next line", |view| {
        view.title = "One agent worked. Every berth is free today.".into();
        lines(view, 7, &["// Every berth", "// is free today."]);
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

const SAID: &str = "The board decides which ferries to show by the time they leave.";

/// An agent answered. It repeats the question, and names a file that is called like a
/// sentence.
fn reply() -> ViewSpec {
    let says = |text: &str| Value::Said {
        text: text.into(),
        by: None,
    };
    let file = "how-the-board-picks-its-ferries.md";
    let reply = Record::new("reply-1", RecordKind::Reply, "What it answered")
        .with(FieldName::Says, says(SAID))
        .with(FieldName::Took, Value::Span { ms: 12_000 });
    let finding = Record::new("finding-1", RecordKind::Finding, file)
        .with(
            FieldName::Says,
            says(&format!("It is written down in {file}.")),
        )
        .with(FieldName::Path, Value::Path(file.into()))
        .with(FieldName::Line, Value::count(3))
        .with(
            FieldName::Code,
            Value::Code("Ferries leave by time.".into()),
        );
    let evidence = Evidence {
        no_needs: false,
        reply: vec![reply.id.clone()],
        parts: vec![Part {
            shows: Shows::Quotes,
            says: None,
            rows: vec![finding.id.clone()],
            fields: vec![FieldName::Says, FieldName::Path],
        }],
        mentions: vec![],
        records: vec![reply, finding],
        from: vec![Source {
            says: file.into(),
            read_ms: 5_000,
        }],
    };
    let question = "How does the board decide which ferries to show?";
    ViewSpec {
        request: question.into(),
        title: question.into(),
        summary: Some("One file has changed since it was read.".into()),
        evidence: Some(Box::new(evidence)),
        followups: vec![],
        ..answer()
    }
}

#[test]
fn an_agent_may_answer_in_the_words_of_the_question_and_of_the_files() {
    let mut view = reply();
    assert_eq!(check_view(&view), Ok(()));
    set_quotations_apart(&mut view);
    assert_eq!(view, reply(), "nothing had to go");
    let long = "Which ferries? ".repeat(30);
    view.title = format!("{}…", &long[..200]);
    view.request = long;
    assert_eq!(
        check_view(&view),
        Ok(()),
        "only the start of a long question"
    );
}

#[test]
fn an_agents_answer_stands_for_nobody_but_the_agent() {
    refuses_of(
        reply,
        &[
            ("its words as the title", |view| view.title = SAID.into()),
            ("an answer without words", |view| {
                evidence(view).records[0].fields.remove(&FieldName::Says);
            }),
            ("words of AkashOS as its own", |view| {
                let own = Field::Known(Value::Words(SAID.into()));
                evidence(view).records[0]
                    .fields
                    .insert(FieldName::Says, own);
            }),
            ("the same words twice", |view| {
                let again = evidence(view).reply[0].clone();
                evidence(view).reply.push(again);
            }),
            ("words that nobody has", |view| {
                evidence(view).reply[0] = RecordId("reply-2".into());
            }),
            ("a link in the question", |view| {
                evidence(view).mentions.push(Mention {
                    words: "the board".into(),
                    record: RecordId("finding-1".into()),
                });
            }),
            ("a button in its words", |view| {
                view.followups = vec![SAID.into()]
            }),
        ],
    );
}

#[test]
fn akash_os_is_silent_rather_than_leave_out_an_answer() {
    let mut view = reply();
    view.summary = Some(SAID.into());
    view.followups = vec![SAID.into(), "Which piers are there?".into()];
    evidence(&mut view).parts[0].says = Some(SAID.into());
    assert!(check_view(&view).is_err());
    set_quotations_apart(&mut view);
    let kept = ViewSpec {
        summary: None,
        followups: vec!["Which piers are there?".into()],
        ..reply()
    };
    assert_eq!(view, kept);
    assert_eq!(check_view(&view), Ok(()));
}
