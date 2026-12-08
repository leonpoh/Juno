//! The consent audit: every approval request, decision, rule match and refusal, with who decided.
//!
//! Kept as an append-only JSON-lines file beside our other state so it survives BrowserOS's own
//! audit retention clean-ups; each record carries the session id, which links it to BrowserOS's
//! per-dispatch audit rows and replay for the same task.

use super::store::{JsonStore, now_ms};
use serde::{Deserialize, Serialize};

const AUDIT_FILE: &str = "consent-audit.jsonl";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditEvent {
    /// An action was held and an approval requested.
    Held,
    /// A held action was approved and performed.
    Approved,
    Declined,
    /// A rule refused an action outright.
    Refused,
    /// The page changed while the action waited, so it was not performed.
    Stale,
    /// An irreversible action went ahead because a standing rule allowed it.
    AllowedByRule,
    /// An Allow item was opened (check, sign-in, permission, answer, access).
    ItemOpened,
    /// An Allow item was decided by the person or cleared by the browser.
    ItemDecided,
    /// A rule was added, changed or removed.
    RuleChanged,
    /// An account was created for the person, or its status changed.
    AccountChanged,
    /// A payment was made, or not completed.
    PaymentChanged,
    /// A page, email or file contained text trying to instruct the agent.
    PageInstructions,
    /// Juno typed a one-time code the agent never saw.
    CodeFilled,
    /// An approved email draft was sent.
    MailSent,
    /// A setting changed with the person's approval (or was undone by them).
    SettingChanged,
    SettingUndone,
    /// The person approved a calendar hold an agent asked for.
    CalendarHold,
    /// The person asked for an irreversible step to be undone.
    UndoAsked,
    /// Changes made on the person's other computer were merged in.
    DeviceSync,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditRecord {
    pub at_ms: i64,
    pub event: AuditEvent,
    /// The action in plain words: "Click \"Submit application\" on boards.greenhouse.io".
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    /// "person", "rule", or "browser".
    pub decided_by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
}

impl AuditRecord {
    #[must_use]
    pub fn new(event: AuditEvent, action: impl Into<String>, decided_by: &str) -> Self {
        Self {
            at_ms: now_ms(),
            event,
            action: action.into(),
            site: None,
            agent: None,
            session: None,
            errand: None,
            rule: None,
            decided_by: decided_by.to_string(),
            item: None,
        }
    }
}

pub struct ConsentAudit {
    store: JsonStore,
}

impl ConsentAudit {
    #[must_use]
    pub fn new(store: JsonStore) -> Self {
        Self { store }
    }

    /// Writes one record. A write failure is logged, never surfaced: the action has already been
    /// decided, and refusing it because a log line failed would strand the agent.
    pub fn record(&self, record: &AuditRecord) {
        if let Err(error) = self.store.append_line(AUDIT_FILE, record) {
            tracing::warn!(%error, "could not write consent audit record");
        }
    }

    #[must_use]
    pub fn recent(&self, limit: usize) -> Vec<AuditRecord> {
        let mut records: Vec<AuditRecord> = self.store.tail_lines(AUDIT_FILE, limit);
        records.reverse();
        records
    }
}
