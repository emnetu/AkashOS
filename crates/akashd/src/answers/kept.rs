//! A kept answer shows what was read then, except for things since deleted. Renew the links
//! and hide deleted items only in the copy going to the window, so undo brings them back.

use akash_proto::{Deed, Field, FieldName, GrantedProject, MAX_SENTENCE, Value, ViewSpec};

use crate::Services;

/// Lets the links lead to what is here now, and takes out those that lead nowhere. `false`
/// if the answer can't be shown today.
pub fn renew(services: &Services, view: &mut ViewSpec) -> bool {
    let Some(evidence) = &mut view.evidence else {
        return super::passes(view);
    };
    let live = services.live.catalog();
    let mut runs = None;
    let mut use_question = false;
    for record in &mut evidence.records {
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
            Some(Deed::ShowItem { id }) => {
                let why = match services.fs.get(id) {
                    Ok(Some(_)) => continue,
                    Ok(None) => "This was deleted.",
                    Err(error) => {
                        tracing::warn!(%error, "could not read an item in a kept answer");
                        "This could not be read."
                    }
                };
                let subject = record.known(FieldName::Task);
                use_question |= evidence.mentions.iter().any(|m| m.record == record.id)
                    || view.title.contains(&record.name)
                    || matches!(subject, Some(Value::Said { text, .. }) if view.title.contains(text));

                // The count in the answer still includes this row.
                record.name = "Item".into();
                record.of = None;
                for field in record.fields.values_mut() {
                    *field = Field::Missing { why: why.into() };
                }
                false
            }
            _ => true,
        };
        if !leads {
            record.opens = None;
        }
    }
    if use_question {
        view.title = akash_cards::in_one_line(&view.request, MAX_SENTENCE - 1);
        evidence.mentions.clear();
        akash_cards::set_quotations_apart(view);
    }
    super::passes(view)
}
