//! `juno_proof`: the agent's side of proof and undo (see `proof.rs`).
//!
//! Agents read the proofs Juno kept (to report what was really done), and carry out undos the
//! person asked for: take one, do it on the site (each step still meets the gate), then say how
//! it went. An agent can't ask for an undo itself; only the person can, from Activity.

use super::{
    Handsoff,
    checks::site_name,
    proof::UndoState,
    tools::{error, schema, str_arg, text},
};
use rmcp::model::{CallToolResult, Tool, ToolAnnotations};
use serde_json::{Value, json};

pub const PROOF_TOOL: &str = "juno_proof";

const DESCRIPTION: &str = "Proof of what you did, and undos the person asked for. After a submit, payment, sign-up or send, Juno keeps the page as proof (address, confirmation lines, screenshot) and tells you whether it saw a confirmation; if it saw none, look at the page and report honestly. action \"list\": recent proofs. action \"undos\": undos the person asked for (juno_status shows a count). action \"take\" with id: take one so no other agent does it; then undo it on the site (each step is approved as usual). action \"finish\" with id, done (true if undone, false if the site wouldn't allow it) and outcome in plain words.";

#[must_use]
pub fn definition() -> Tool {
    Tool::new(
        PROOF_TOOL,
        DESCRIPTION,
        schema(json!({
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": ["list", "undos", "take", "finish"]},
                "id": {"type": "string"},
                "done": {"type": "boolean"},
                "outcome": {"type": "string"}
            },
            "required": ["action"]
        })),
    )
    .with_annotations(
        ToolAnnotations::with_title("Proof and undo")
            .read_only(false)
            .destructive(false)
            .idempotent(false),
    )
}

fn summary(proof: &super::proof::Proof) -> Value {
    json!({
        "id": proof.id,
        "did": proof.action,
        "url": proof.url,
        "by": proof.agent,
        "confirmed": proof.confirmed(),
        "confirmation": proof.confirmation,
        "undo": proof.undo.text,
        "undoState": proof.undo_request.as_ref().map(|request| request.state),
        "undoNote": proof.undo_request.as_ref().and_then(|request| request.note.clone()),
    })
}

pub async fn call(handsoff: &Handsoff, session: &str, agent: &str, args: &Value) -> CallToolResult {
    match str_arg(args, "action").as_deref() {
        Some("list") => {
            let errand = handsoff.errand_for_session(session).await;
            let proofs: Vec<Value> = handsoff
                .proofs
                .list()
                .await
                .iter()
                .filter(|proof| {
                    proof.agent == agent || (errand.is_some() && proof.errand == errand)
                })
                .take(20)
                .map(summary)
                .collect();
            text(
                json!({"proofs": proofs}),
                format!("{} proof(s).", proofs.len()),
            )
        }
        Some("undos") => {
            let asked: Vec<Value> = handsoff.proofs.asked().await.iter().map(summary).collect();
            text(
                json!({"undos": asked}),
                if asked.is_empty() {
                    "No undos asked for.".to_string()
                } else {
                    format!(
                        "{} undo(s) asked for. Take one before starting it.",
                        asked.len()
                    )
                },
            )
        }
        Some("take") => {
            let Some(id) = str_arg(args, "id") else {
                return error("juno_proof take: \"id\" is required.");
            };
            match handsoff.proofs.take_undo(&id, agent).await {
                Ok(proof) => text(
                    json!({"taken": id, "url": proof.url, "did": proof.action, "note": proof.undo_request.and_then(|request| request.note)}),
                    "Yours. Undo it on the site, then call finish.",
                ),
                Err(reason) => error(format!("juno_proof take: {reason}")),
            }
        }
        Some("finish") => {
            let (Some(id), Some(done), Some(outcome)) = (
                str_arg(args, "id"),
                args.get("done").and_then(Value::as_bool),
                str_arg(args, "outcome"),
            ) else {
                return error("juno_proof finish: \"id\", \"done\" and \"outcome\" are required.");
            };
            let proof = match handsoff.proofs.finish_undo(&id, agent, done, outcome).await {
                Ok(proof) => proof,
                Err(reason) => return error(format!("juno_proof finish: {reason}")),
            };
            let outcome = proof
                .undo_request
                .as_ref()
                .and_then(|request| request.outcome.clone());
            let where_ = proof
                .site
                .as_deref()
                .map_or_else(|| "the site".into(), site_name);
            let headline = if proof
                .undo_request
                .as_ref()
                .is_some_and(|request| request.state == UndoState::Done)
            {
                format!("Undone on {where_}")
            } else {
                format!("Couldn't undo on {where_}")
            };
            handsoff
                .inbox
                .post_update(
                    format!("undo:{}", proof.id),
                    headline,
                    outcome,
                    proof.site.clone(),
                    proof.errand.clone(),
                    agent,
                )
                .await;
            text(
                json!({"finished": id}),
                "Recorded, and the person was told.",
            )
        }
        _ => error("juno_proof: action must be list, undos, take or finish."),
    }
}
