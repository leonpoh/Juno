//! "Why it did that": every page-changing step an agent takes, with its reason and its element.
//!
//! ```text
//!  juno_status { step, why } ─► Mission: the agent's current step and reason
//!  gate::evaluate (any step but a read) ─► Steps::record: what, which element, where, the
//!                                         outcome, and the step and reason reported last
//!  Activity ─► GET /steps ─► each step in one line; hover or "Show me" rings the element
//! ```
//!
//! Reasons are the agent's own words from its last status report, so a step taken without one
//! shows none rather than a guess. Steps are kept as JSON lines beside the consent audit; the
//! values typed into fields are never stored here (the audit and the approval cards have those
//! where they are needed).

use super::{
    allow::ItemTarget,
    store::{JsonStore, now_ms},
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tokio::sync::Mutex;

const STEPS_FILE: &str = "steps.jsonl";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StepOutcome {
    /// The gate let it through (the step itself may still have failed on the page).
    Done,
    /// Held for the person's approval.
    Waiting,
    Refused,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub id: String,
    pub at_ms: i64,
    pub session: String,
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<String>,
    /// In plain words: "Submit \"Submit application\" on boards.greenhouse.io".
    pub action: String,
    /// The element it touched, to ring in the live tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<ItemTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_id: Option<i64>,
    /// The step the agent reported it was on ("Filling the Acme form").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// Why, in the agent's words ("The posting asks for a portfolio link").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    pub outcome: StepOutcome,
}

pub struct Steps {
    store: JsonStore,
    /// The last step per session, so an agent re-sending a held call is one line, not twenty.
    last: Mutex<HashMap<String, (String, StepOutcome)>>,
}

impl Steps {
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        Self {
            store,
            last: Mutex::new(HashMap::new()),
        }
    }

    /// Records a step, unless it repeats the session's last one exactly.
    pub async fn record(&self, mut step: Step) -> Option<Step> {
        let key = (step.action.clone(), step.outcome);
        {
            let mut last = self.last.lock().await;
            if last.get(&step.session) == Some(&key) && step.outcome != StepOutcome::Done {
                return None;
            }
            last.insert(step.session.clone(), key);
        }
        step.id = format!("step-{}", ulid::Ulid::new());
        step.at_ms = now_ms();
        if let Err(error) = self.store.append_line(STEPS_FILE, &step) {
            tracing::warn!(%error, "could not record an activity step");
        }
        Some(step)
    }

    /// Newest first; only one errand's or one agent's when asked.
    pub fn recent(&self, limit: usize, errand: Option<&str>, agent: Option<&str>) -> Vec<Step> {
        let mut steps: Vec<Step> = self
            .store
            .tail_lines(STEPS_FILE, limit.saturating_mul(4).max(limit));
        steps.reverse();
        steps
            .into_iter()
            .filter(|step| errand.is_none_or(|errand| step.errand.as_deref() == Some(errand)))
            .filter(|step| agent.is_none_or(|agent| step.agent == agent))
            .take(limit)
            .collect()
    }

    /// One task's steps, newest first. Reads further back than `recent`, since a task's steps
    /// can sit behind many others.
    pub fn for_session(&self, session: &str, limit: usize) -> Vec<Step> {
        let mut steps: Vec<Step> = self.store.tail_lines(STEPS_FILE, 5_000);
        steps.reverse();
        steps
            .into_iter()
            .filter(|step| step.session == session)
            .take(limit)
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<Step> {
        self.store
            .tail_lines::<Step>(STEPS_FILE, 5_000)
            .into_iter()
            .find(|step| step.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(action: &str, outcome: StepOutcome) -> Step {
        Step {
            id: String::new(),
            at_ms: 0,
            session: "s1".into(),
            agent: "Claude".into(),
            errand: Some("e1".into()),
            action: action.into(),
            element: None,
            url: None,
            page: Some(1),
            tab_id: None,
            step: Some("Filling the form".into()),
            why: Some("The form asks for it".into()),
            outcome,
        }
    }

    #[tokio::test]
    async fn steps_are_kept_newest_first_and_held_repeats_collapse() {
        let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let steps = Steps::open(JsonStore::at(dir.path().to_path_buf()));
        assert!(
            steps
                .record(step("Fill in a form", StepOutcome::Done))
                .await
                .is_some()
        );
        assert!(
            steps
                .record(step("Submit", StepOutcome::Waiting))
                .await
                .is_some()
        );
        assert!(
            steps
                .record(step("Submit", StepOutcome::Waiting))
                .await
                .is_none()
        );
        let done = steps
            .record(step("Submit", StepOutcome::Done))
            .await
            .unwrap_or_else(|| unreachable!());
        let recent = steps.recent(10, Some("e1"), None);
        assert_eq!(recent.len(), 3);
        assert_eq!(recent[0].outcome, StepOutcome::Done);
        assert_eq!(recent[2].action, "Fill in a form");
        assert!(steps.recent(10, Some("other"), None).is_empty());
        assert_eq!(
            steps.for_session(&recent[0].session, 10).len(),
            recent
                .iter()
                .filter(|step| step.session == recent[0].session)
                .count()
        );
        assert!(steps.for_session("no-such-task", 10).is_empty());
        assert_eq!(
            steps.get(&done.id).map(|step| step.why),
            Some(Some("The form asks for it".into()))
        );
    }
}
