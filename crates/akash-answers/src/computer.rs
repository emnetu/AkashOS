//! "Why is my computer slow?" The sentence comes with the reading. Below it stands what was
//! measured, so nobody has to believe it.

use std::cmp::Reverse;

use akash_proto::{
    Deed, FieldName, MachineOwner, MachineReading, MachineScope, Part, ProviderId, Record,
    RecordKind, Shows, Unit, Value, WorkloadReading,
};

use crate::{Answer, Clock, name};

/// Loads below the sentence. The ones that take the most come first.
const LOADS: usize = 11;

/// `called` knows the name of an agent, or in which project a terminal is.
pub fn computer(
    reading: &MachineReading,
    called: impl Fn(&MachineOwner) -> Option<String>,
    clock: Clock,
) -> Answer {
    let whole = &reading.current;
    let answer = Answer::new(reading.why_slow.clone(), place(whole.scope), clock);
    let mut answer = answer.then(&["What are the agents doing?"]);
    if whole.processor_percent.is_none() && whole.memory_used_bytes.is_none() {
        return answer;
    }
    let all = format!("All of {}", place(whole.scope));
    let all = Record::new("all", RecordKind::Load, all);
    let all = measured(all, whole.processor_percent, whole.memory_used_bytes);
    let all = match (whole.memory_used_bytes, whole.memory_limit_bytes) {
        (Some(used), of @ Some(_)) => all.with(FieldName::Memory, Value::Bytes { used, of }),
        _ => all,
    };
    let mut loads: Vec<Vec<&WorkloadReading>> = Vec::new();
    for load in &reading.workloads {
        let same = |all: &&mut Vec<&WorkloadReading>| {
            all[0].owner == load.owner && all[0].scope == load.scope
        };
        match loads.iter_mut().find(same) {
            Some(all) => all.push(load),
            None => loads.push(vec![load]),
        }
    }
    let share = |all: &[&WorkloadReading]| {
        let shares: Option<Vec<f32>> = all.iter().map(|load| load.processor_percent).collect();
        shares.map(|shares| shares.iter().sum::<f32>())
    };
    // An unknown share isn't a small one, but it can't be put in order.
    loads.sort_by_key(|all| Reverse(share(all).map(|share| (share * 10.0) as i64)));
    let records = loads.iter().take(LOADS).enumerate().map(|(i, all)| {
        let load = all[0];
        let mut said = match called(&load.owner) {
            Some(known) => name(&known, "Something AkashOS started"),
            None => what(&load.owner),
        };
        // Its share is one of its own place, so it doesn't belong to the first row.
        if load.scope != whole.scope {
            said = format!("{said}, in {}", place(load.scope));
        }
        let record = Record::new(format!("load-{i}"), RecordKind::Load, said);
        let record = match all.len() {
            1 => measured(record, share(all), load.resident_bytes),
            // Programs share memory. Added up, it would be more than there is.
            _ => measured(record, share(all), None).without(
                FieldName::Memory,
                "It is several programs, and they share some of it.",
            ),
        };
        match &load.owner {
            MachineOwner::Agent { run_id } => record.opens(Deed::ReviewRun {
                run: run_id.clone(),
            }),
            MachineOwner::Terminal { session_id } => record.opens(Deed::ShowTerminal {
                session: session_id.clone(),
            }),
            _ => record,
        }
    });
    let records: Vec<Record> = std::iter::once(all).chain(records).collect();
    answer.evidence.parts.push(Part {
        shows: Shows::Table,
        says: None,
        rows: records.iter().map(|record| record.id.clone()).collect(),
        fields: vec![FieldName::Processor, FieldName::Memory],
    });
    answer.evidence.records = records;
    answer
}

fn measured(record: Record, processor: Option<f32>, memory: Option<u64>) -> Record {
    let record = match processor {
        Some(share) => record.with(
            FieldName::Processor,
            Value::Number {
                value: (f64::from(share) * 10.0).round() / 10.0,
                unit: Unit::Percent,
                between: None,
            },
        ),
        None => record.without(FieldName::Processor, "It wasn't measured."),
    };
    match memory {
        Some(used) => record.with(FieldName::Memory, Value::Bytes { used, of: None }),
        None => record.without(FieldName::Memory, "It wasn't measured."),
    }
}

fn place(scope: MachineScope) -> &'static str {
    match scope {
        MachineScope::Container => "the AkashOS container",
        MachineScope::WorkspaceContainer => "the workspace container",
        MachineScope::VirtualMachine => "the virtual machine",
        MachineScope::Computer | MachineScope::Unavailable => "this computer",
    }
}

fn what(owner: &MachineOwner) -> String {
    match owner {
        MachineOwner::AkashOs => "AkashOS itself".into(),
        MachineOwner::Provider { provider } => match provider {
            ProviderId::Claude => "Claude".into(),
            ProviderId::Gpt => "GPT".into(),
            ProviderId::Copilot => "Copilot".into(),
        },
        MachineOwner::Terminal { .. } => "A terminal".into(),
        MachineOwner::DevServer { server } => {
            format!("The development server on port {}", server.port)
        }
        MachineOwner::Agent { .. } => "An agent".into(),
    }
}
