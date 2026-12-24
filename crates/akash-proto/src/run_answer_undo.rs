use serde::{Deserialize, Serialize};

use crate::{QuestionId, RunId};

/// Takes back the latest answer in the sample day, while the person has changed nothing
/// else. Returns a complete [`RunUpdates`](crate::RunUpdates) with a new cursor and
/// `present`. A run can have fewer steps after this.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunAnswerUndo {
    pub run_id: RunId,
    pub question_id: QuestionId,
    /// Exactly what came with [`QuestionState::Answered`](crate::QuestionState::Answered).
    pub seen: String,
}

#[test]
fn real_and_older_answers_have_no_receipt() {
    use crate::QuestionState;
    use serde_json::json;

    let old = json!({
        "is": "answered", "at_ms": 12, "answer": {"with": "choice", "choice": 1},
        "read_ms": null, "used": null
    });
    let state: QuestionState = serde_json::from_value(old.clone()).unwrap();
    assert!(matches!(state, QuestionState::Answered { seen: None, .. }));
    assert_eq!(serde_json::to_value(state).unwrap(), old);
}
