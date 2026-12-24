//! An invented day of someone who directs many agents, played instead of real runs.

#![allow(dead_code)]

mod events;
mod pictures;
mod story;
mod told;
mod when;

#[cfg(test)]
mod tests {
    use super::told;

    #[test]
    fn the_days_files_can_be_read() {
        let (told, added) = (told::told(), told::added());
        let known = |who: &akash_proto::RunId| told.agents.iter().any(|agent| agent.id == *who);
        assert_eq!(told.agents.len(), 12);
        assert!(added.steps.keys().all(known) && added.summaries.keys().all(known));
        assert_eq!(added.ends.len(), 12);
    }
}
