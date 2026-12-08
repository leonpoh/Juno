//! `juno_jobs`: the agent's side of the job pipeline (see `jobs.rs` for the stages).
//!
//! The person decides twice per application, both in the Allow inbox or on the Jobs screen:
//! once on the shortlist (which roles are worth applying to) and once on the review card (what
//! is sent). Everything in between is the agent's work; everything the person approved is kept.

use super::{
    Handsoff,
    allow::{ItemKind, ItemState, LabelledValue, OpenItem, Remember},
    jobs::{AnswerSource, Draft, DraftAnswer, Job, Proposal, Stage, SubmittedCopy},
    store::now_ms,
    tools::{error, open_and_wait, schema, str_arg, text},
};
use rmcp::model::{CallToolResult, Tool, ToolAnnotations};
use serde_json::{Value, json};

pub const JOBS_TOOL: &str = "juno_jobs";

const DESCRIPTION: &str = "The person's job pipeline. Quality over volume: apply only to roles the person approved on a shortlist, prefer the employer's own careers page over job boards, never invent experience. Actions: \"shortlist\" proposes roles (company, title, location, url, description, fit 0-100 against the person's profile, reasons, concerns, salary, contact) and asks the person once for the list; \"status\" lists the pipeline or one job (key); \"draft\" stores a tailored CV, cover note and answers for a shortlisted job, each answer marked profile, answer_bank or drafted, and puts the review card in front of the person; only after it is approved fill and submit the real form; \"submitted\" records the confirmation and the exact values sent; \"update\" moves a job to interview or closed. Pacing limits (per day, per employer) are enforced here.";

#[must_use]
pub fn definition() -> Tool {
    Tool::new(
        JOBS_TOOL,
        DESCRIPTION,
        schema(json!({
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": ["shortlist", "status", "draft", "submitted", "update"]},
                "jobs": {"type": "array", "items": {"type": "object", "properties": {
                    "company": {"type": "string"}, "title": {"type": "string"}, "location": {"type": "string"},
                    "url": {"type": "string"}, "source": {"type": "string"}, "description": {"type": "string"},
                    "fit": {"type": "integer", "minimum": 0, "maximum": 100},
                    "reasons": {"type": "array", "items": {"type": "string"}},
                    "concerns": {"type": "array", "items": {"type": "string"}},
                    "salary": {"type": "string"}, "contact": {"type": "string"}
                }, "required": ["company", "title", "url"]}},
                "key": {"type": "string", "description": "A job's key from shortlist or status."},
                "cv": {"type": "string", "description": "draft: the tailored CV text."},
                "cvFile": {"type": "string", "description": "draft: the CV file to upload, from juno_profile cvs."},
                "coverNote": {"type": "string"},
                "answers": {"type": "array", "items": {"type": "object", "properties": {
                    "question": {"type": "string"}, "answer": {"type": "string"},
                    "source": {"type": "string", "enum": ["profile", "answer_bank", "drafted"]}
                }, "required": ["question", "answer", "source"]}},
                "confirmation": {"type": "string"},
                "url": {"type": "string"},
                "pageValues": {"type": "array", "items": {"type": "object", "properties": {
                    "label": {"type": "string"}, "value": {"type": "string"}
                }, "required": ["label", "value"]}},
                "stage": {"type": "string", "enum": ["interview", "closed"]},
                "note": {"type": "string"}
            },
            "required": ["action"]
        })),
    )
    .with_annotations(
        ToolAnnotations::with_title("Job pipeline")
            .read_only(false)
            .destructive(false)
            .idempotent(false),
    )
}

/// Applies decisions the person made on shortlist and review items while no agent was waiting.
pub async fn settle(handsoff: &Handsoff) {
    for job in handsoff.jobs.pipeline().await.jobs.into_values() {
        let Some(item_id) = job.item.clone() else {
            continue;
        };
        let Some(item) = handsoff.inbox.get(&item_id).await else {
            // The item is gone (consumed, or the server restarted): the agent asks again.
            handsoff.jobs.update(&job.key, |job| job.item = None).await;
            continue;
        };
        apply(handsoff, &job, item.state, item.answer.as_deref()).await;
        if !matches!(item.state, ItemState::Pending | ItemState::Later) {
            // The item may cover several jobs (a shortlist): consume it once all have moved.
            if handsoff.jobs.by_item(&item_id).await.is_empty() {
                handsoff.inbox.consume(&item_id).await;
            }
        }
    }
}

/// Moves one job for a decided item.
async fn apply(handsoff: &Handsoff, job: &Job, state: ItemState, answer: Option<&str>) {
    let next = match (job.stage, state) {
        (Stage::Proposed, ItemState::Approved | ItemState::Done) => Some((
            Stage::Shortlisted,
            "You approved it for the shortlist".to_string(),
        )),
        (Stage::Proposed, ItemState::Declined) => {
            Some((Stage::Skipped, "You skipped it".to_string()))
        }
        (Stage::ReadyForReview, ItemState::Approved | ItemState::Done) => {
            Some((Stage::Approved, "You approved the application".to_string()))
        }
        (Stage::ReadyForReview, ItemState::Declined) => Some((
            Stage::Drafting,
            match answer {
                Some(change) => format!("You asked for changes: {change}"),
                None => "You asked for changes".to_string(),
            },
        )),
        _ => None,
    };
    if let Some((stage, note)) = next {
        handsoff.jobs.move_to(&job.key, stage, note).await;
        handsoff.jobs.update(&job.key, |job| job.item = None).await;
    }
}

fn brief(job: &Job) -> Value {
    json!({
        "key": job.key,
        "company": job.company,
        "title": job.title,
        "location": job.location,
        "stage": job.stage,
        "fit": job.fit,
        "flags": job.flags,
        "aggregator": job.aggregator,
        "url": job.url,
        "lastNote": job.history.last().map(|note| note.note.clone()),
    })
}

pub async fn call(handsoff: &Handsoff, session: &str, agent: &str, args: &Value) -> CallToolResult {
    settle(handsoff).await;
    match str_arg(args, "action").as_deref() {
        Some("shortlist") => shortlist(handsoff, session, agent, args).await,
        Some("status") => {
            if let Some(key) = str_arg(args, "key") {
                return match handsoff.jobs.get(&key).await {
                    Some(job) => text(json!(job), job.stage.label()),
                    None => error(format!("juno_jobs: no job {key}.")),
                };
            }
            let pipeline = handsoff.jobs.pipeline().await;
            let mut jobs: Vec<&Job> = pipeline.jobs.values().collect();
            jobs.sort_by(|a, b| a.stage.cmp(&b.stage).then(b.fit.cmp(&a.fit)));
            let list: Vec<Value> = jobs.into_iter().map(brief).collect();
            text(
                json!({"jobs": list, "pacing": pipeline.pacing}),
                "Work on shortlisted jobs, best fit first. Jobs waiting for the person are theirs to decide.",
            )
        }
        Some("draft") => draft(handsoff, session, agent, args).await,
        Some("submitted") => {
            let Some(key) = str_arg(args, "key") else {
                return error("juno_jobs submitted: \"key\" is required.");
            };
            let Some(job) = handsoff.jobs.get(&key).await else {
                return error(format!("juno_jobs: no job {key}."));
            };
            if job.stage != Stage::Approved {
                return error(format!(
                    "juno_jobs submitted: {} is \"{}\", not approved by the person. Nothing to record.",
                    job.company,
                    job.stage.label()
                ));
            }
            let page_values: Vec<LabelledValue> = args
                .get("pageValues")
                .and_then(Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(|value| {
                            Some(LabelledValue {
                                label: str_arg(value, "label")?,
                                value: str_arg(value, "value")?,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let confirmation = str_arg(args, "confirmation");
            let job = handsoff
                .jobs
                .update(&key, |job| {
                    job.submitted = Some(SubmittedCopy {
                        at_ms: now_ms(),
                        confirmation: confirmation.clone(),
                        url: str_arg(args, "url"),
                        draft: job.draft.clone().unwrap_or_default(),
                        page_values,
                    });
                    job.stage = Stage::Submitted;
                    job.history.push(super::accounts::HistoryNote {
                        at_ms: now_ms(),
                        note: match &confirmation {
                            Some(number) => format!("Submitted ({number})"),
                            None => "Submitted".into(),
                        },
                    });
                })
                .await;
            let mut audit = super::audit::AuditRecord::new(
                super::audit::AuditEvent::Approved,
                format!(
                    "Application sent to {} for {}",
                    job.as_ref().map_or("", |job| job.company.as_str()),
                    job.as_ref().map_or("", |job| job.title.as_str())
                ),
                "person",
            );
            audit.session = Some(session.to_string());
            audit.agent = Some(agent.to_string());
            audit.site = job.as_ref().map(|job| job.site.clone());
            handsoff.audit.record(&audit);
            text(
                json!({"key": key, "stage": "submitted"}),
                "Recorded with the exact copy sent. Move on to the next shortlisted job.",
            )
        }
        Some("update") => {
            let (Some(key), Some(stage)) = (str_arg(args, "key"), str_arg(args, "stage")) else {
                return error("juno_jobs update: \"key\" and \"stage\" are required.");
            };
            let stage = match stage.as_str() {
                "interview" => Stage::Interview,
                "closed" => Stage::Closed,
                _ => return error("juno_jobs update: stage must be interview or closed."),
            };
            let note = str_arg(args, "note").unwrap_or_else(|| stage.label().to_string());
            match handsoff.jobs.move_to(&key, stage, note).await {
                Some(job) => text(brief(&job), "Pipeline updated."),
                None => error(format!("juno_jobs: no job {key}.")),
            }
        }
        _ => error("juno_jobs: action must be shortlist, status, draft, submitted or update."),
    }
}

async fn shortlist(
    handsoff: &Handsoff,
    session: &str,
    agent: &str,
    args: &Value,
) -> CallToolResult {
    let proposals: Vec<Proposal> = args
        .get("jobs")
        .cloned()
        .and_then(|jobs| serde_json::from_value(jobs).ok())
        .unwrap_or_default();
    if proposals.is_empty() {
        return error("juno_jobs shortlist: \"jobs\" needs at least one role.");
    }
    let errand = handsoff.errand_for_session(session).await;
    let (added, duplicates) = handsoff
        .jobs
        .propose(proposals, agent, session, errand.clone())
        .await;
    if added.is_empty() {
        return text(
            json!({"added": 0, "duplicates": duplicates}),
            "All of these are already in the pipeline.",
        );
    }
    let mut values: Vec<LabelledValue> = added
        .iter()
        .take(8)
        .map(|job| LabelledValue {
            label: format!("Fit {}", job.fit),
            value: format!(
                "{} · {}{}{}",
                job.company,
                job.title,
                if job.location.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", job.location)
                },
                if job.flags.is_empty() {
                    String::new()
                } else {
                    format!(" · check: {}", job.flags.join(", "))
                }
            ),
        })
        .collect();
    if added.len() > 8 {
        values.push(LabelledValue {
            label: "And".into(),
            value: format!("{} more on the Jobs screen", added.len() - 8),
        });
    }
    let keys: Vec<String> = added.iter().map(|job| job.key.clone()).collect();
    let item = open_and_wait(
        handsoff,
        OpenItem {
            kind: Some(ItemKind::Approve),
            fingerprint: format!("shortlist:{session}:{}", keys.join(",")),
            headline: format!(
                "Apply to {} {}?",
                added.len(),
                if added.len() == 1 { "role" } else { "roles" }
            ),
            detail: Some("Approve them all here, or pick one by one on the Jobs screen.".into()),
            values,
            errand,
            agent: agent.to_string(),
            session: session.to_string(),
            remember_options: vec![Remember::Once],
            ..OpenItem::default()
        },
    )
    .await;
    for key in &keys {
        let item_id = item.id.clone();
        handsoff
            .jobs
            .update(key, |job| job.item = Some(item_id))
            .await;
    }
    for key in &keys {
        if let Some(job) = handsoff.jobs.get(key).await {
            apply(handsoff, &job, item.state, item.answer.as_deref()).await;
        }
    }
    let jobs: Vec<Value> = {
        let mut list = Vec::new();
        for key in &keys {
            if let Some(job) = handsoff.jobs.get(key).await {
                list.push(brief(&job));
            }
        }
        list
    };
    let waiting = matches!(item.state, ItemState::Pending | ItemState::Later);
    text(
        json!({"added": jobs, "duplicates": duplicates, "awaitingPerson": waiting}),
        if waiting {
            "The shortlist is with the person. Check back with action status; draft only jobs that become shortlisted."
        } else {
            "The person decided. Draft the shortlisted jobs, best fit first."
        },
    )
}

async fn draft(handsoff: &Handsoff, session: &str, agent: &str, args: &Value) -> CallToolResult {
    let Some(key) = str_arg(args, "key") else {
        return error("juno_jobs draft: \"key\" is required.");
    };
    let Some(job) = handsoff.jobs.get(&key).await else {
        return error(format!("juno_jobs: no job {key}."));
    };
    if !matches!(
        job.stage,
        Stage::Shortlisted | Stage::Drafting | Stage::ReadyForReview
    ) {
        return error(format!(
            "juno_jobs draft: {} is \"{}\". Only shortlisted jobs are drafted.",
            job.company,
            job.stage.label()
        ));
    }
    if let Err(refusal) = handsoff.jobs.check_pace(&key, now_ms()).await {
        return text(json!({"status": "paced", "key": key}), refusal.message());
    }
    let mut answers: Vec<DraftAnswer> = args
        .get("answers")
        .cloned()
        .and_then(|answers| serde_json::from_value(answers).ok())
        .unwrap_or_default();
    // An answer claimed to come from the profile or answer bank must really be there; if not,
    // it is shown to the person as drafted text, highlighted for review.
    let claimed: Vec<(String, String)> = answers
        .iter()
        .filter(|answer| answer.source != AnswerSource::Drafted)
        .map(|answer| (answer.question.clone(), answer.answer.clone()))
        .collect();
    let unbacked = handsoff.profile.unbacked(&claimed).await;
    let mut relabelled = Vec::new();
    for answer in &mut answers {
        if answer.source != AnswerSource::Drafted
            && unbacked
                .iter()
                .any(|(question, _)| question == &answer.question)
        {
            answer.source = AnswerSource::Drafted;
            relabelled.push(answer.question.clone());
        }
    }
    let drafted = answers
        .iter()
        .filter(|answer| answer.source == AnswerSource::Drafted)
        .count();
    let draft = Draft {
        cv: str_arg(args, "cv").unwrap_or_default(),
        cv_file: str_arg(args, "cvFile"),
        cover_note: str_arg(args, "coverNote"),
        answers,
        updated_ms: now_ms(),
    };
    let cover_preview = draft.cover_note.as_deref().map(|note| {
        let mut preview: String = note.chars().take(240).collect();
        if note.chars().count() > 240 {
            preview.push('…');
        }
        preview
    });
    handsoff
        .jobs
        .update(&key, |job| {
            job.draft = Some(draft.clone());
            job.stage = Stage::ReadyForReview;
            job.history.push(super::accounts::HistoryNote {
                at_ms: now_ms(),
                note: format!("Drafted by {agent}"),
            });
        })
        .await;
    let mut values = vec![LabelledValue {
        label: "Role".into(),
        value: format!("{} · {}", job.company, job.title),
    }];
    if let Some(file) = &draft.cv_file {
        values.push(LabelledValue {
            label: "CV".into(),
            value: file.clone(),
        });
    }
    if let Some(preview) = cover_preview {
        values.push(LabelledValue {
            label: "Cover note".into(),
            value: preview,
        });
    }
    values.push(LabelledValue {
        label: "Answers".into(),
        value: format!(
            "{} from your profile, {drafted} written for this role",
            draft.answers.len() - drafted
        ),
    });
    if !job.flags.is_empty() {
        values.push(LabelledValue {
            label: "Check".into(),
            value: job.flags.join(", "),
        });
    }
    let errand = handsoff.errand_for_session(session).await;
    let item = open_and_wait(
        handsoff,
        OpenItem {
            kind: Some(ItemKind::Approve),
            fingerprint: format!("review:{key}:{}", draft.updated_ms),
            headline: format!("Send your application to {}?", job.company),
            detail: Some("Open it on the Jobs screen to read the job next to your CV and answers. Written-for-this-role text is highlighted.".into()),
            values,
            cannot_undo: Some(format!("Sends your application to {}. Employers see it straight away.", job.company)),
            site: Some(job.site.clone()),
            errand,
            agent: agent.to_string(),
            session: session.to_string(),
            remember_options: vec![Remember::Once],
            ..OpenItem::default()
        },
    )
    .await;
    let item_id = item.id.clone();
    handsoff
        .jobs
        .update(&key, |job| job.item = Some(item_id))
        .await;
    if let Some(job) = handsoff.jobs.get(&key).await {
        apply(handsoff, &job, item.state, item.answer.as_deref()).await;
    }
    let job = handsoff.jobs.get(&key).await;
    let stage = job.as_ref().map(|job| job.stage);
    text(
        json!({
            "key": key,
            "stage": stage,
            "relabelledAsDrafted": relabelled,
            "lastNote": job.as_ref().and_then(|job| job.history.last().map(|note| note.note.clone())),
        }),
        match stage {
            Some(Stage::Approved) => {
                "Approved. Fill the real form with exactly these values (juno_page_tools, juno_use_tool), press Submit with act, then call submitted with the confirmation."
            }
            Some(Stage::Drafting) => {
                "The person asked for changes (see lastNote). Redraft and call draft again."
            }
            _ => {
                "The review card is with the person. Draft the next shortlisted job meanwhile; check back with status."
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::handsoff::{
        allow::{DecisionAction, ItemDecision},
        classify::{ActionInput, PageControl},
        gate::{self, GateOutcome, GateRequest},
        store::JsonStore,
    };
    use std::time::Duration;

    /// Decides the newest pending inbox item once it appears.
    async fn decide_next(
        handsoff: &Handsoff,
        headline: &str,
        action: DecisionAction,
        answer: Option<&str>,
    ) {
        for _ in 0..1000 {
            if let Some(item) = handsoff.inbox.items().await.into_iter().rev().find(|item| {
                item.state == ItemState::Pending && item.headline.starts_with(headline)
            }) {
                handsoff
                    .inbox
                    .decide(
                        &item.id,
                        &ItemDecision {
                            action,
                            remember: None,
                            answer: answer.map(str::to_string),
                        },
                    )
                    .await;
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    fn submit(session: &str) -> GateRequest {
        GateRequest {
            session: session.into(),
            agent: "Claude".into(),
            input: ActionInput {
                tool: "act".into(),
                act_kind: Some("click".into()),
                target: Some(PageControl {
                    role: "button".into(),
                    name: "Submit Application".into(),
                }),
                ..ActionInput::default()
            },
            page: Some(1),
            url: Some("https://boards.greenhouse.io/acme/jobs/1".into()),
            call_key: "act:submit".into(),
            ..GateRequest::default()
        }
    }

    #[tokio::test]
    async fn shortlist_review_submit_flow_asks_twice_and_keeps_the_copy() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let handsoff = Handsoff::with_store(JsonStore::at(dir.path().to_path_buf()));
        let role = json!({
            "company": "Acme", "title": "Product Manager", "location": "Singapore",
            "url": "https://boards.greenhouse.io/acme/jobs/1",
            "description": "Own the payments roadmap with engineering and design. ".repeat(6),
            "fit": 82, "reasons": ["Payments"]
        });
        let shortlist = json!({"action": "shortlist", "jobs": [role]});
        let (result, ()) = tokio::join!(
            call(&handsoff, "s1", "Claude", &shortlist),
            decide_next(&handsoff, "Apply to", DecisionAction::Approve, None),
        );
        let added = result.structured_content.unwrap_or_default();
        assert_eq!(added["added"][0]["stage"], "shortlisted");
        let key = added["added"][0]["key"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        // Submitting before the review card is approved is held by the gate as usual.
        assert!(matches!(
            gate::evaluate(&handsoff, submit("s1"), Duration::ZERO).await,
            GateOutcome::Hold { .. }
        ));

        let draft = json!({"action": "draft", "key": key, "cv": "Leon's CV", "coverNote": "Dear Acme",
            "answers": [{"question": "Why Acme?", "answer": "I love payments", "source": "profile"}]});
        let (result, ()) = tokio::join!(
            call(&handsoff, "s1", "Claude", &draft),
            decide_next(
                &handsoff,
                "Send your application",
                DecisionAction::Decline,
                Some("Shorter cover note")
            ),
        );
        let value = result.structured_content.unwrap_or_default();
        assert_eq!(value["stage"], "drafting");
        assert_eq!(value["relabelledAsDrafted"][0], "Why Acme?");
        assert_eq!(
            value["lastNote"],
            "You asked for changes: Shorter cover note"
        );

        let (result, ()) = tokio::join!(
            call(&handsoff, "s1", "Claude", &draft),
            decide_next(
                &handsoff,
                "Send your application",
                DecisionAction::Approve,
                None
            ),
        );
        assert_eq!(
            result.structured_content.unwrap_or_default()["stage"],
            "approved"
        );
        // The approved review card covers this session's Submit on that site, and nobody else's.
        assert!(matches!(
            gate::evaluate(&handsoff, submit("s2"), Duration::ZERO).await,
            GateOutcome::Hold { .. }
        ));
        assert_eq!(
            gate::evaluate(&handsoff, submit("s1"), Duration::ZERO).await,
            GateOutcome::Proceed
        );
        call(
            &handsoff,
            "s1",
            "Claude",
            &json!({"action": "submitted", "key": key, "confirmation": "GH-42"}),
        )
        .await;
        let job = handsoff
            .jobs
            .get(&key)
            .await
            .ok_or_else(|| anyhow::anyhow!("lost"))?;
        assert_eq!(job.stage, Stage::Submitted);
        let copy = job.submitted.ok_or_else(|| anyhow::anyhow!("no copy"))?;
        assert_eq!(copy.confirmation.as_deref(), Some("GH-42"));
        assert_eq!(copy.draft.cover_note.as_deref(), Some("Dear Acme"));
        Ok(())
    }
}
