//! `juno_settings`: how an agent asks to change a setting (see `settings.rs`).
//!
//! The agent describes the change; Juno checks it, shows the person the current and new value on
//! an Approve card, and applies it only once the person approves. The agent never approves and
//! never edits a setting directly.

use super::{
    Handsoff,
    allow::{ItemKind, ItemState, LabelledValue, OpenItem, Remember},
    audit::{AuditEvent, AuditRecord},
    settings::{self, Change},
    tools::{error, open_and_wait, schema, str_arg, text},
};
use rmcp::model::{CallToolResult, Tool, ToolAnnotations};
use serde_json::{Value, json};

pub const SETTINGS_TOOL: &str = "juno_settings";

const DESCRIPTION: &str = "Ask the person to change a setting. You can't change settings yourself, and Juno's own pages and the browser's settings pages are closed to you. action \"request\" with change (one of: {setting:\"rule\", kind, effect: allow|ask|never, scope:{type:\"all\"}|{type:\"agent\",agent}|{type:\"site\",site}|{type:\"errand\",errand}}; {setting:\"removeRule\", id}; {setting:\"spendingLimits\", perPayment?, perDay?, perErrand? in cents}; {setting:\"tokenAllowance\", agent, perDay}; {setting:\"signupCaps\", perDay?, perSite?}; {setting:\"sitePermission\", site, permission: geolocation|notifications|videoCapture|audioCapture|clipboardReadWrite|midi, value: granted|denied|prompt}) and why, in plain words. The person sees the current and new value and decides; call again with the same change to keep waiting. action \"history\": changes made so far.";

#[must_use]
pub fn definition() -> Tool {
    Tool::new(
        SETTINGS_TOOL,
        DESCRIPTION,
        schema(json!({
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": ["request", "history"]},
                "change": {"type": "object"},
                "why": {"type": "string"}
            },
            "required": ["action"]
        })),
    )
    .with_annotations(
        ToolAnnotations::with_title("Ask to change a setting")
            .read_only(false)
            .destructive(false)
            .idempotent(false),
    )
}

pub async fn call(
    handsoff: &Handsoff,
    session: &str,
    agent: &str,
    args: &Value,
    browser: Option<&browseros_core::BrowserView>,
) -> CallToolResult {
    match str_arg(args, "action").as_deref() {
        Some("request") => request(handsoff, session, agent, args, browser).await,
        Some("history") => {
            let log = handsoff.settings.log().await;
            let entries: Vec<Value> = log
                .iter()
                .rev()
                .take(30)
                .map(|record| {
                    json!({"setting": record.setting, "from": record.from, "to": record.to,
                           "by": record.agent, "undone": record.undone})
                })
                .collect();
            text(
                json!({"changes": entries}),
                format!("{} change(s).", log.len()),
            )
        }
        _ => error("juno_settings: action must be request or history."),
    }
}

async fn request(
    handsoff: &Handsoff,
    session: &str,
    agent: &str,
    args: &Value,
    browser: Option<&browseros_core::BrowserView>,
) -> CallToolResult {
    let Some(raw) = args.get("change") else {
        return error("juno_settings request: \"change\" is required.");
    };
    let change: Change = match serde_json::from_value(raw.clone()) {
        Ok(change) => change,
        Err(failure) => {
            return error(format!(
                "juno_settings request: that change isn't one Juno knows ({failure})."
            ));
        }
    };
    let why = str_arg(args, "why");
    let described = match settings::describe(handsoff, &change).await {
        Ok(described) => described,
        Err(reason) => return error(format!("juno_settings request: {reason}")),
    };
    let mut values = vec![
        LabelledValue {
            label: "Setting".into(),
            value: described.setting.clone(),
        },
        LabelledValue {
            label: "Now".into(),
            value: described.from.clone(),
        },
        LabelledValue {
            label: "Change to".into(),
            value: described.to.clone(),
        },
    ];
    if let Some(why) = &why {
        values.push(LabelledValue {
            label: "Why".into(),
            value: why.clone(),
        });
    }
    let item = open_and_wait(
        handsoff,
        OpenItem {
            kind: Some(ItemKind::Approve),
            fingerprint: format!("setting:{agent}:{raw}"),
            headline: described.headline.clone(),
            detail: Some(format!(
                "{agent} asked for this. Only you can approve it, and you can undo it afterwards."
            )),
            values,
            errand: handsoff.errand_for_session(session).await,
            agent: agent.to_string(),
            session: session.to_string(),
            remember_options: vec![Remember::Once],
            ..OpenItem::default()
        },
    )
    .await;
    match item.state {
        ItemState::Pending | ItemState::Later => text(
            json!({"status": "awaiting_approval", "requestId": item.id}),
            "The change is with the person. Call again with the same change to keep waiting; carry on meanwhile if you can.",
        ),
        ItemState::Declined => text(
            json!({"status": "declined"}),
            "The person declined this change. Work within the current settings.",
        ),
        ItemState::Approved | ItemState::Done => {
            let undo = match settings::apply(handsoff, &change, browser).await {
                Ok(undo) => undo,
                Err(reason) => return error(format!("Approved, but not applied: {reason}")),
            };
            let record = settings::record(handsoff, agent, why, &described, change, undo).await;
            let mut audit = AuditRecord::new(
                AuditEvent::SettingChanged,
                format!("{}: {} → {}", record.setting, record.from, record.to),
                "person",
            );
            audit.agent = Some(agent.to_string());
            audit.session = Some(session.to_string());
            audit.item = Some(item.id.clone());
            audit.rule = Some(record.id.clone());
            handsoff.audit.record(&audit);
            text(
                json!({"status": "changed", "changeId": record.id}),
                format!("Changed: {} is now {}.", record.setting, record.to),
            )
        }
    }
}
