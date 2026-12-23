//! What slows the computer down, as far as AkashOS can measure it.

use std::{sync::Arc, time::Duration};

use akash_answers::{Answer, Clock};
use akash_proto::{MachineOwner, MachineReading, MachineScope};
use tokio::time::timeout;

use super::wait;
use crate::Services;

/// A share of the processor takes two observations, a second apart.
const SETTLING: Duration = Duration::from_millis(1500);

pub async fn computer(services: &Arc<Services>, clock: Clock) -> Option<Answer> {
    let readings = wait(services, |services| services.kernel.subscribe_machine()).await?;
    let mut readings = readings
        .inspect_err(|error| tracing::error!(%error, "could not start machine readings"))
        .ok()?;
    let mut reading = readings.next().await?;
    let settles = async {
        while is_settling(&reading) {
            match readings.next().await {
                Some(next) => reading = next,
                None => break,
            }
        }
    };
    let _ = timeout(SETTLING, settles).await;
    let live = services.live.catalog();
    let called = |owner: &MachineOwner| match owner {
        MachineOwner::Terminal { session_id } => {
            let mut open = live.terminals.iter();
            let terminal = open.find(|terminal| terminal.session_id == *session_id)?;
            let mut projects = live.projects.iter();
            let project = projects.find(|project| project.project_id == terminal.project_id)?;
            Some(format!("The terminal in {}", project.name))
        }
        _ => None,
    };
    Some(akash_answers::computer(&reading, called, clock))
}

fn is_settling(reading: &MachineReading) -> bool {
    let sample = &reading.current;
    sample.scope != MachineScope::Unavailable && sample.processor_percent.is_none()
}
