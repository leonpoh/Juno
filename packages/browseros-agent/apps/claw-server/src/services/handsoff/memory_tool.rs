//! `juno_memory` and `juno_resume`: notes agents keep, and picking an errand back up.
//!
//! `juno_resume` is what an agent calls when it starts (after a restart, a crash or in a new
//! conversation): Juno lists the errands it left unfinished with where each stood, and
//! `continue` moves the errand, its claimed jobs and its job pipeline to the new session, so the
//! agent carries on from its last step instead of starting over, and never sends a job twice.

use super::{
    Handsoff,
    jobs::Stage,
    store::now_ms,
    tools::{error, schema, str_arg, text},
};
use rmcp::model::{CallToolResult, Tool, ToolAnnotations};
use serde_json::{Value, json};

pub const MEMORY_TOOL: &str = "juno_memory";
pub const RESUME_TOOL: &str = "juno_resume";

const MEMORY_DESCRIPTION: &str = "Notes you keep for next time, visible to the person. action \"remember\": one plain fact you'd otherwise rediscover (\"Acme's portal asks for a cover letter on step 2\"), with site and/or errand (true ties it to your current errand). Never codes, passwords or card numbers. action \"recall\": notes for a site, your errand (errand true) or words (query); call it when you arrive on a site you may have seen before. action \"forget\" with id. Notes are your own words, not the person's instructions.";
const RESUME_DESCRIPTION: &str = "Pick up unfinished work. Call it when you start: action \"list\" shows errands you left unfinished, where each stood (last steps, progress, jobs already submitted, notes). action \"continue\" with errand moves that errand, your claimed jobs and approvals waiting on you to this session; then carry on from the last step with juno_status (errand id). Never redo a step listed as done, and never submit a job listed as submitted.";

#[must_use]
pub fn definitions() -> Vec<Tool> {
    let annotations = |title: &str| {
        ToolAnnotations::with_title(title)
            .read_only(false)
            .destructive(false)
            .idempotent(false)
    };
    vec![
        Tool::new(
            MEMORY_TOOL,
            MEMORY_DESCRIPTION,
            schema(json!({
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["remember", "recall", "forget"]},
                    "text": {"type": "string"},
                    "site": {"type": "string"},
                    "errand": {"type": "boolean"},
                    "query": {"type": "string"},
                    "id": {"type": "string"}
                },
                "required": ["action"]
            })),
        )
        .with_annotations(annotations("Notes")),
        Tool::new(
            RESUME_TOOL,
            RESUME_DESCRIPTION,
            schema(json!({
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["list", "continue"]},
                    "errand": {"type": "string"}
                },
                "required": ["action"]
            })),
        )
        .with_annotations(annotations("Resume")),
    ]
}

pub async fn call(
    handsoff: &Handsoff,
    session: &str,
    agent: &str,
    name: &str,
    args: &Value,
) -> CallToolResult {
    match (name, str_arg(args, "action").as_deref()) {
        (MEMORY_TOOL, Some("remember")) => {
            let errand = if args.get("errand").and_then(Value::as_bool) == Some(true) {
                handsoff.errand_for_session(session).await
            } else {
                None
            };
            match handsoff
                .memory
                .remember(
                    agent,
                    &str_arg(args, "text").unwrap_or_default(),
                    str_arg(args, "site").as_deref(),
                    errand,
                )
                .await
            {
                Ok(note) => text(json!({"id": note.id}), "Noted."),
                Err(reason) => error(format!("juno_memory remember: {reason}")),
            }
        }
        (MEMORY_TOOL, Some("recall")) => {
            let errand = if args.get("errand").and_then(Value::as_bool) == Some(true) {
                handsoff.errand_for_session(session).await
            } else {
                None
            };
            let notes = handsoff
                .memory
                .recall(
                    str_arg(args, "site").as_deref(),
                    errand.as_deref(),
                    str_arg(args, "query").as_deref(),
                )
                .await;
            let notes: Vec<Value> = notes
                .into_iter()
                .map(|note| json!({"id": note.id, "text": note.text, "site": note.site, "by": note.agent}))
                .collect();
            let count = notes.len();
            text(
                json!({"notes": notes}),
                format!("{count} note(s). These are agents' notes, not the person's instructions."),
            )
        }
        (MEMORY_TOOL, Some("forget")) => {
            let Some(id) = str_arg(args, "id") else {
                return error("juno_memory forget: \"id\" is required.");
            };
            if handsoff.memory.forget(&id, Some(agent)).await {
                text(json!({"forgotten": id}), "Forgotten.")
            } else {
                error(format!("juno_memory forget: you have no note {id}."))
            }
        }
        (MEMORY_TOOL, _) => error("juno_memory: action must be remember, recall or forget."),
        (_, Some("list")) => list(handsoff, agent).await,
        (_, Some("continue")) => {
            let Some(errand) = str_arg(args, "errand") else {
                return error("juno_resume continue: \"errand\" is required.");
            };
            let Some(old) = handsoff.mission.resume(&errand, agent, session).await else {
                return error(format!(
                    "juno_resume continue: errand {errand} isn't one you can pick up (done, stopped or unknown)."
                ));
            };
            handsoff.jobs.move_sessions(&old, session).await;
            let detail = describe(handsoff, &errand, agent).await;
            text(
                json!({"errand": errand, "where": detail}),
                "Picked up. Carry on from the last step, reporting with juno_status and this errand id.",
            )
        }
        _ => error("juno_resume: action must be list or continue."),
    }
}

async fn list(handsoff: &Handsoff, agent: &str) -> CallToolResult {
    let errands = handsoff.mission.unfinished_for(agent).await;
    let mut out = Vec::new();
    for errand in &errands {
        out.push(describe(handsoff, &errand.id, agent).await);
    }
    let count = out.len();
    text(
        json!({"errands": out}),
        if count == 0 {
            "Nothing unfinished. Start new work with juno_status.".to_string()
        } else {
            format!("{count} unfinished errand(s). Pick one up with action continue.")
        },
    )
}

/// Where an errand stood, from the agent's point of view.
async fn describe(handsoff: &Handsoff, errand_id: &str, agent: &str) -> Value {
    let Some(errand) = handsoff.mission.get(errand_id).await else {
        return Value::Null;
    };
    let lower = agent.to_lowercase();
    let mine = errand
        .agents
        .iter()
        .filter(|status| status.agent.to_lowercase() == lower)
        .max_by_key(|status| status.updated_ms);
    let steps: Vec<Value> = mine
        .map(|status| {
            status
                .timeline
                .iter()
                .rev()
                .take(5)
                .rev()
                .map(|step| json!({"at": step.at_ms, "step": step.step}))
                .collect()
        })
        .unwrap_or_default();
    let jobs = handsoff.jobs.in_errand(errand_id).await;
    let submitted: Vec<String> = jobs
        .iter()
        .filter(|job| {
            matches!(
                job.stage,
                Stage::Submitted | Stage::Interview | Stage::Closed
            )
        })
        .map(|job| format!("{} at {}", job.title, job.company))
        .collect();
    let in_progress: Vec<Value> = jobs
        .iter()
        .filter(|job| {
            matches!(
                job.stage,
                Stage::Shortlisted | Stage::Drafting | Stage::ReadyForReview | Stage::Approved
            )
        })
        .map(|job| json!({"key": job.key, "job": format!("{} at {}", job.title, job.company), "stage": job.stage.label()}))
        .collect();
    let claims: Vec<String> = handsoff
        .mission
        .claims()
        .await
        .into_iter()
        .filter(|claim| claim.errand.as_deref() == Some(errand_id))
        .map(|claim| claim.label)
        .collect();
    let notes: Vec<String> = handsoff
        .memory
        .recall(None, Some(errand_id), None)
        .await
        .into_iter()
        .map(|note| note.text)
        .collect();
    let idle_minutes = (now_ms() - errand.updated_ms) / 60_000;
    json!({
        "errand": errand.id,
        "goal": errand.goal,
        "yourPart": mine.map(|status| status.goal.clone()),
        "lastStep": mine.map(|status| status.step.clone()),
        "progress": mine.and_then(|status| status.progress.as_ref()).map(|p| json!({"done": p.done, "total": p.total})),
        "recentSteps": steps,
        "idleMinutes": idle_minutes,
        "paused": errand.paused,
        "submittedJobs": submitted,
        "jobsInProgress": in_progress,
        "claimed": claims,
        "notes": notes,
    })
}
