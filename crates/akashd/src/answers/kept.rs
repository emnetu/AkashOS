//! An answer that somebody kept goes on saying what it said when it was read. Only its links
//! are made anew, because a project has another id after every start.

use akash_proto::{Deed, GrantedProject, ViewSpec};

use crate::Services;

/// Lets the links lead to what is here now, and takes out those that lead nowhere. `false`
/// if the answer can't be shown today.
pub fn renew(services: &Services, view: &mut ViewSpec) -> bool {
    let live = services.live.catalog();
    let mut runs = None;
    let records = view.evidence.iter_mut().flat_map(|all| &mut all.records);
    for record in records {
        let place = record.of.as_ref();
        let is_here = |granted: &&GrantedProject| place.is_some_and(|at| at.0 == granted.place.0);
        let leads = match &mut record.opens {
            Some(
                Deed::OpenFile { project, .. }
                | Deed::Compare { project, .. }
                | Deed::Find {
                    project: Some(project),
                    ..
                },
            ) => match live.projects.iter().find(is_here) {
                Some(granted) => {
                    project.clone_from(&granted.project_id);
                    true
                }
                None => false,
            },
            Some(Deed::ShowTerminal { session }) => {
                let mut open = live.terminals.iter();
                open.any(|terminal| terminal.session_id == *session)
            }
            Some(Deed::ReviewRun { run }) => {
                let runs = runs.get_or_insert_with(|| services.runs.since(0).runs);
                runs.iter().any(|known| known.run_id == *run)
            }
            _ => true,
        };
        if !leads {
            record.opens = None;
        }
    }
    akash_cards::check_view(view).is_ok()
}
