use akash_answers::{Answer, Clock, computer};
use akash_proto::*;

const NOW: i64 = 1_770_109_200_000;
const GB: u64 = 1 << 30;

const CLOCK: Clock = Clock {
    now_ms: NOW,
    utc_offset_min: 60,
};

fn sample(scope: MachineScope) -> MachineSample {
    MachineSample {
        scope,
        at_ms: NOW,
        processor_percent: None,
        memory_used_bytes: None,
        memory_limit_bytes: None,
        volumes_used_bytes: None,
        volumes_free_bytes: None,
        network_in_bytes_per_second: None,
        network_out_bytes_per_second: None,
    }
}

fn load(owner: MachineOwner, processor: Option<f32>, memory: Option<u64>) -> WorkloadReading {
    WorkloadReading {
        owner,
        scope: MachineScope::Container,
        at_ms: NOW,
        processor_percent: processor,
        resident_bytes: memory,
    }
}

fn agent(id: &str) -> MachineOwner {
    MachineOwner::Agent {
        run_id: RunId(id.into()),
    }
}

fn called(owner: &MachineOwner) -> Option<String> {
    (*owner == agent("run-1")).then(|| "Kite".into())
}

fn shown(answer: Answer) -> ViewSpec {
    let view = answer.view("a-1".into(), "Why is my computer slow?".into(), CLOCK);
    assert_eq!(akash_cards::check_view(&view), Ok(()));
    view
}

/// Name, share of the processor and memory of every row, in order.
fn rows(view: &ViewSpec) -> Vec<(String, String, String)> {
    let evidence = view.evidence.as_ref().unwrap();
    let said = |record: &Record, field| match &record.fields[&field] {
        Field::Missing { why } => why.clone(),
        Field::Known(Value::Number { value, .. }) => format!("{value}%"),
        Field::Known(Value::Bytes { used, of }) => match of {
            Some(of) => format!("{} of {} GB", used / GB, of / GB),
            None => format!("{} GB", used / GB),
        },
        Field::Known(other) => panic!("{other:?}"),
    };
    let row = |id| {
        let record = evidence.records.iter().find(|r| &r.id == id).unwrap();
        let processor = said(record, FieldName::Processor);
        (
            record.name.clone(),
            processor,
            said(record, FieldName::Memory),
        )
    };
    evidence.parts[0].rows.iter().map(row).collect()
}

#[test]
fn without_readings_the_sentence_says_what_cannot_be_seen_and_nothing_else_does() {
    let why = "Usage readings are not available to AkashOS on Windows; check CPU and memory in \
               Task Manager.";
    let reading = MachineReading {
        current: sample(MachineScope::Unavailable),
        workloads: vec![],
        why_slow: why.into(),
        history: vec![],
    };
    let view = shown(computer(&reading, called, CLOCK));
    assert_eq!(view.title, why);
    let evidence = view.evidence.unwrap();
    assert!(evidence.parts.is_empty() && evidence.records.is_empty());
}

#[test]
fn whatever_takes_the_most_comes_first_and_nothing_is_added_up_that_overlaps() {
    let terminal = MachineOwner::Terminal {
        session_id: SessionId("s-1".into()),
    };
    let elsewhere = WorkloadReading {
        scope: MachineScope::WorkspaceContainer,
        ..load(terminal.clone(), Some(30.0), Some(GB))
    };
    let reading = MachineReading {
        current: MachineSample {
            processor_percent: Some(97.04),
            memory_used_bytes: Some(7 * GB),
            memory_limit_bytes: Some(16 * GB),
            ..sample(MachineScope::Container)
        },
        workloads: vec![
            load(MachineOwner::AkashOs, Some(1.26), Some(GB)),
            load(agent("run-2"), None, None),
            load(agent("run-1"), Some(50.0), Some(2 * GB)),
            load(terminal, Some(0.0), Some(GB)),
            load(agent("run-1"), Some(41.0), Some(3 * GB)),
            elsewhere,
        ],
        why_slow: "An agent is using 91% of the CPU in the AkashOS container.".into(),
        history: vec![],
    };
    let view = shown(computer(&reading, called, CLOCK));
    let shared = "It is several programs, and they share some of it.";
    let unknown = "It wasn't measured.";
    let known = [
        ("All of the AkashOS container", "97%", "7 of 16 GB"),
        ("Kite", "91%", shared),
        ("A terminal, in the workspace container", "30%", "1 GB"),
        ("AkashOS itself", "1.3%", "1 GB"),
        ("A terminal", "0%", "1 GB"),
        ("An agent", unknown, unknown),
    ];
    let known =
        known.map(|(name, processor, memory)| (name.into(), processor.into(), memory.into()));
    assert_eq!(rows(&view), known);
}
