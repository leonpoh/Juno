//! Juno's agent-facing MCP tools.
//!
//! These sit beside BrowserOS's own tools and give agents the structured channel mission control
//! is built on: report status as data, ask the person through the Allow inbox, claim a job in the
//! shared ledger, and finish an errand with proof. They change no page, so they skip the dispatch
//! guards; anything page-changing still goes through the gate.

use super::{
    Handsoff,
    allow::{ItemKind, ItemState, LabelledValue, OpenItem, Remember},
    audit::{AuditEvent, AuditRecord},
    mission::{AgentStatus, Blocker, Claim, Progress},
    store::{now_ms, site_of},
};
use rmcp::model::{CallToolResult, ContentBlock, Tool, ToolAnnotations};
use serde_json::{Value, json};
use std::time::Duration;

pub const STATUS_TOOL: &str = "juno_status";
pub const ASK_TOOL: &str = "juno_ask";
pub const CLAIM_TOOL: &str = "juno_claim";
pub const DONE_TOOL: &str = "juno_done";
pub const PROFILE_TOOL: &str = "juno_profile";
pub use super::accounts_tool::ACCOUNTS_TOOL;
pub use super::calendar_tool::CALENDAR_TOOL;
pub use super::files_tool::FILES_TOOL;
pub use super::jobs_tool::JOBS_TOOL;
pub use super::mail_tool::{CODE_TOOL, MAIL_TOOL};
pub use super::memory_tool::{MEMORY_TOOL, RESUME_TOOL};
pub use super::page_tools_tool::{PAGE_TOOLS_TOOL, USE_TOOL_TOOL};
pub use super::pay_tool::PAY_TOOL;
pub use super::proof_tool::PROOF_TOOL;
pub use super::settings_tool::SETTINGS_TOOL;
pub use super::watch_tool::WATCH_TOOL;

const ASK_WAIT: Duration = Duration::from_secs(20);

const STATUS_DESCRIPTION: &str = "Report what you are doing to the person's mission control, as data. Call it when you start an errand, at each meaningful step (not every click), and when blocked. `step` is intent in plain words, e.g. \"Filling in Grab's Workday application, page 3 of 6\". Returns your errand id, any redirect from the person, and your remaining budget. If it says paused or stopped, stop page work.";
const ASK_DESCRIPTION: &str = "Ask the person for something through Juno's Allow inbox instead of reporting an error or guessing: an answer to a new question (kind \"answer\"), a sign-in (\"sign_in\"), permission to use a site or data (\"permission\"), a check (\"check\"), or a site that refuses you (\"access\"). Never invent facts about the person: ask. Waits up to 20 s; if still waiting, call again with the returned requestId. Carry on with other work meanwhile if you can.";
const CLAIM_DESCRIPTION: &str = "Claim a job in the shared ledger before starting it, so two agents never do the same thing (e.g. apply to one role found on two sites). `key` names the job, e.g. \"Acme | Software Engineer | Singapore\". If someone else holds it, skip it.";
const PROFILE_DESCRIPTION: &str = "The person's Vault: their own facts and answers. Use it for every value you fill about them; never invent one. action \"get\": fields by name (fullName, firstName, lastName, email, phone, location, address, linkedin, github, portfolio, rightToWork, noticePeriod, salaryExpectation, workHistory, education, skills, cvs, or any other field the Vault holds); fields that need the person's OK open an Allow item and come back as \"awaiting_person\". action \"answer\": the saved answer to a form question; a new question is asked once in the Allow inbox and saved. action \"learn\": save a fact about the person you came across, so nobody types it again: \"field\" (a name like phone, address, homeAddress, shirtSize, skills) with \"value\" and \"from\" (where you saw it, e.g. \"your CV\", \"acme.com account page\"), or a \"job\" / \"school\" read from their CV. Save only facts about the person themselves, shown on a page they own or in a file they gave you, never guesses. Plain facts save at once (the person can undo); identity numbers, money and health are refused, so ask the person with action answer instead; passwords, codes and card numbers are never saved. action \"check\": read-back before submitting, lists any value not backed by the Vault.";
const DONE_DESCRIPTION: &str = "Finish your errand with a short summary and proof (confirmation numbers, links, what was sent). Shown on the errand's card as Done.";

pub(super) fn schema(value: Value) -> rmcp::model::JsonObject {
    match value {
        Value::Object(map) => map,
        _ => rmcp::model::JsonObject::new(),
    }
}

#[must_use]
pub fn tools() -> Vec<Tool> {
    let annotations = |title: &str| {
        ToolAnnotations::with_title(title)
            .read_only(false)
            .destructive(false)
            .idempotent(false)
    };
    vec![
        Tool::new(
            STATUS_TOOL,
            STATUS_DESCRIPTION,
            schema(json!({
                "type": "object",
                "properties": {
                    "errand": {"type": "string", "description": "Errand id from an earlier report. Omit to start or continue your current errand."},
                    "errandGoal": {"type": "string", "description": "The whole errand's goal, when starting one, e.g. \"Apply to 10 product roles in Singapore\"."},
                    "goal": {"type": "string", "description": "Your own part of it."},
                    "step": {"type": "string", "description": "What you are doing now, in plain words."},
                    "why": {"type": "string", "description": "Why, in one line, e.g. \"The posting asks for a portfolio link\". Shown beside each action you take until your next report."},
                    "done": {"type": "integer", "minimum": 0},
                    "total": {"type": "integer", "minimum": 0},
                    "site": {"type": "string", "description": "URL or host you are working on."},
                    "blocker": {"type": "object", "properties": {
                        "kind": {"type": "string"}, "site": {"type": "string"}, "whatIsWaiting": {"type": "string"}
                    }, "required": ["kind"]},
                    "nextAsk": {"type": "string"},
                    "tokens": {"type": "object", "description": "Model tokens you used since your last report, so the person sees spend and limits apply. Set metered false on a flat subscription.", "properties": {
                        "input": {"type": "integer", "minimum": 0},
                        "output": {"type": "integer", "minimum": 0},
                        "model": {"type": "string"},
                        "metered": {"type": "boolean"}
                    }}
                },
                "required": ["goal", "step"]
            })),
        )
        .with_annotations(annotations("Report status")),
        Tool::new(
            ASK_TOOL,
            ASK_DESCRIPTION,
            schema(json!({
                "type": "object",
                "properties": {
                    "kind": {"type": "string", "enum": ["answer", "sign_in", "permission", "check", "access", "other"]},
                    "headline": {"type": "string", "description": "What you need, in plain words: \"Willing to relocate?\", \"Sign in to Workday (Grab careers) to continue\". Never 'error' or 'blocked'."},
                    "detail": {"type": "string", "description": "Where it is used or why."},
                    "site": {"type": "string"},
                    "whatIsWaiting": {"type": "string", "description": "e.g. \"3 applications\"."},
                    "choices": {"type": "array", "items": {"type": "string"}, "description": "Suggested answers, if any."},
                    "requestId": {"type": "string", "description": "To keep waiting on an earlier ask."}
                },
                "required": ["kind", "headline"]
            })),
        )
        .with_annotations(annotations("Ask the person")),
        Tool::new(
            CLAIM_TOOL,
            CLAIM_DESCRIPTION,
            schema(json!({
                "type": "object",
                "properties": {
                    "key": {"type": "string"},
                    "label": {"type": "string"}
                },
                "required": ["key"]
            })),
        )
        .with_annotations(annotations("Claim a job")),
        Tool::new(
            DONE_TOOL,
            DONE_DESCRIPTION,
            schema(json!({
                "type": "object",
                "properties": {
                    "summary": {"type": "string"},
                    "proof": {"type": "array", "items": {"type": "object", "properties": {
                        "label": {"type": "string"}, "value": {"type": "string"}
                    }, "required": ["label", "value"]}}
                },
                "required": ["summary"]
            })),
        )
        .with_annotations(annotations("Finish errand")),
        Tool::new(
            PROFILE_TOOL,
            PROFILE_DESCRIPTION,
            schema(json!({
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["get", "answer", "learn", "check"]},
                    "fields": {"type": "array", "items": {"type": "string"}},
                    "field": {"type": "string", "description": "learn: the field's name."},
                    "value": {"type": "string", "description": "learn: the fact, exactly as shown."},
                    "from": {"type": "string", "description": "learn: where you saw it, in a few words."},
                    "job": {"type": "object", "description": "learn: a job from their CV.", "properties": {
                        "company": {"type": "string"}, "title": {"type": "string"}, "start": {"type": "string"},
                        "end": {"type": "string"}, "location": {"type": "string"}, "summary": {"type": "string"},
                        "achievements": {"type": "array", "items": {"type": "string"}}
                    }},
                    "school": {"type": "object", "description": "learn: a school or course from their CV.", "properties": {
                        "school": {"type": "string"}, "qualification": {"type": "string"}, "field": {"type": "string"},
                        "start": {"type": "string"}, "end": {"type": "string"}
                    }},
                    "question": {"type": "string"},
                    "site": {"type": "string", "description": "Where the value will be used (URL or host)."},
                    "values": {"type": "array", "items": {"type": "object", "properties": {
                        "label": {"type": "string"}, "value": {"type": "string"}
                    }, "required": ["label", "value"]}},
                    "requestId": {"type": "string"}
                },
                "required": ["action"]
            })),
        )
        .with_annotations(
            ToolAnnotations::with_title("Vault")
                .read_only(false)
                .destructive(false)
                .idempotent(true),
        ),
        super::accounts_tool::definition(),
        super::jobs_tool::definition(),
        super::pay_tool::definition(),
    ]
    .into_iter()
    .chain(super::page_tools_tool::definitions())
    .chain(super::mail_tool::definitions())
    .chain(std::iter::once(super::files_tool::definition()))
    .chain(std::iter::once(super::settings_tool::definition()))
    .chain(std::iter::once(super::watch_tool::definition()))
    .chain(super::memory_tool::definitions())
    .chain(std::iter::once(super::calendar_tool::definition()))
    .chain(std::iter::once(super::proof_tool::definition()))
    .collect()
}

#[must_use]
pub fn is_tool(name: &str) -> bool {
    matches!(
        name,
        STATUS_TOOL
            | ASK_TOOL
            | CLAIM_TOOL
            | DONE_TOOL
            | PROFILE_TOOL
            | ACCOUNTS_TOOL
            | JOBS_TOOL
            | PAY_TOOL
            | PAGE_TOOLS_TOOL
            | USE_TOOL_TOOL
            | CODE_TOOL
            | MAIL_TOOL
            | FILES_TOOL
            | SETTINGS_TOOL
            | WATCH_TOOL
            | MEMORY_TOOL
            | RESUME_TOOL
            | CALENDAR_TOOL
            | PROOF_TOOL
    )
}

/// Juno tools that read or fill pages, so the server captures the session's browser view.
#[must_use]
pub fn needs_browser(name: &str) -> bool {
    matches!(
        name,
        ACCOUNTS_TOOL | PAY_TOOL | PAGE_TOOLS_TOOL | USE_TOOL_TOOL | CODE_TOOL | SETTINGS_TOOL
    )
}

#[must_use]
pub fn tool(name: &str) -> Option<Tool> {
    tools().into_iter().find(|tool| tool.name == name)
}

pub(super) fn text(value: Value, message: impl Into<String>) -> CallToolResult {
    let mut result = CallToolResult::success(vec![ContentBlock::text(format!(
        "{} {}",
        value,
        message.into()
    ))]);
    result.structured_content = Some(value);
    result
}

pub(super) fn error(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message.into())])
}

pub(super) fn str_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// Runs one of Juno's tools for an agent session. `browser` is the session's captured view,
/// present only for tools that touch the browser (see [`needs_browser`]).
pub async fn call(
    handsoff: &Handsoff,
    session: &str,
    agent: &str,
    name: &str,
    args: &Value,
    browser: Option<&browseros_core::BrowserView>,
) -> CallToolResult {
    handsoff.agents.seen(agent).await;
    match name {
        STATUS_TOOL => status(handsoff, session, agent, args).await,
        ASK_TOOL => ask(handsoff, session, agent, args).await,
        CLAIM_TOOL => claim(handsoff, session, agent, args).await,
        DONE_TOOL => done(handsoff, session, args).await,
        PROFILE_TOOL => profile(handsoff, session, agent, args).await,
        ACCOUNTS_TOOL => super::accounts_tool::call(handsoff, session, agent, args, browser).await,
        JOBS_TOOL => super::jobs_tool::call(handsoff, session, agent, args).await,
        PAY_TOOL => super::pay_tool::call(handsoff, session, agent, args, browser).await,
        PAGE_TOOLS_TOOL | USE_TOOL_TOOL => {
            super::page_tools_tool::call(handsoff, session, agent, name, args, browser).await
        }
        FILES_TOOL => super::files_tool::call(handsoff, session, agent, args).await,
        MEMORY_TOOL | RESUME_TOOL => {
            super::memory_tool::call(handsoff, session, agent, name, args).await
        }
        WATCH_TOOL => super::watch_tool::call(handsoff, session, agent, args).await,
        CALENDAR_TOOL => super::calendar_tool::call(handsoff, session, agent, args).await,
        PROOF_TOOL => super::proof_tool::call(handsoff, session, agent, args).await,
        SETTINGS_TOOL => super::settings_tool::call(handsoff, session, agent, args, browser).await,
        CODE_TOOL | MAIL_TOOL => {
            super::mail_tool::call(handsoff, session, agent, name, args, browser).await
        }
        _ => error(format!("Unknown Juno tool {name}")),
    }
}

async fn status(handsoff: &Handsoff, session: &str, agent: &str, args: &Value) -> CallToolResult {
    let (Some(goal), Some(step)) = (str_arg(args, "goal"), str_arg(args, "step")) else {
        return error("juno_status: \"goal\" and \"step\" are required.");
    };
    let progress = match (
        args.get("done").and_then(Value::as_u64),
        args.get("total").and_then(Value::as_u64),
    ) {
        (Some(done), Some(total)) => Some(Progress {
            done: u32::try_from(done).unwrap_or(u32::MAX),
            total: u32::try_from(total).unwrap_or(u32::MAX),
        }),
        _ => None,
    };
    let blocker = args.get("blocker").and_then(|blocker| {
        Some(Blocker {
            kind: str_arg(blocker, "kind")?,
            site: str_arg(blocker, "site"),
            what_is_waiting: str_arg(blocker, "whatIsWaiting"),
        })
    });
    let sites = str_arg(args, "site")
        .map(|site| site_of(&site).unwrap_or(site))
        .into_iter()
        .collect();
    let errand = handsoff
        .mission
        .report(
            str_arg(args, "errand").as_deref(),
            str_arg(args, "errandGoal").as_deref(),
            AgentStatus {
                session: session.to_string(),
                agent: agent.to_string(),
                goal,
                step,
                why: str_arg(args, "why"),
                progress,
                blocker,
                next_ask: str_arg(args, "nextAsk"),
                sites,
                updated_ms: now_ms(),
                timeline: Vec::new(),
            },
        )
        .await;
    // A redirect is handed over once.
    let redirect = errand.redirect.clone();
    if redirect.is_some() {
        handsoff
            .mission
            .update(&errand.id, |errand| errand.redirect = None)
            .await;
    }
    let state = if errand.stopped_reason.is_some() {
        "stopped"
    } else if errand.paused {
        "paused"
    } else {
        "working"
    };
    let now = now_ms();
    let tokens = match args.get("tokens") {
        Some(tokens) => Some(report_tokens(handsoff, session, agent, &errand.id, tokens).await),
        None => None,
    };
    let state = match (&tokens, state) {
        (Some(standing), "working") if standing.over => "over_token_budget",
        (_, state) => state,
    };
    let watch_hits = handsoff.watches.waiting_hits(agent).await;
    let undo_requests = handsoff.proofs.asked().await.len();
    let browser_profile = handsoff
        .browser_profiles
        .required(agent, Some(&errand.id))
        .await
        .map(|required| json!({"name": required.profile.name, "browserProfileId": required.profile.id,
            "note": "Work only in this browser profile: browser_target set with this browserProfileId before any page work."}));
    text(
        json!({
            "errand": errand.id,
            "state": state,
            "watchHits": watch_hits,
            "undoRequests": undo_requests,
            "browserProfile": browser_profile,
            "tokens": tokens.as_ref().map(|standing| json!({
                "usedToday": standing.used_today,
                "allowanceToday": standing.allowance,
            })),
            "redirect": redirect,
            "budget": {
                "actionsLeft": errand.budget.max_actions.saturating_sub(errand.actions_used),
                "minutesLeft": errand.budget.max_minutes.saturating_sub(errand.minutes_used(now)),
            }
        }),
        match (state, &redirect) {
            ("stopped", _) => "The person stopped this errand: stop page work and summarise.",
            ("paused", _) => "The person paused this errand: stop page work and check back later.",
            ("over_token_budget", _) => {
                "Today's token allowance is used up. Juno asked the person for more in the Allow inbox; stop page work and check back later."
            }
            (_, Some(_)) => "The person redirected this errand: follow the redirect.",
            _ if watch_hits > 0 => "Noted. Your watches found something new: call juno_watch hits.",
            _ => "Noted.",
        },
    )
}

/// Adds a usage report to the token ledger. Over the day's allowance, an Approve item asks the
/// person for one more allowance (one item per agent per day, however many reports arrive).
async fn report_tokens(
    handsoff: &Handsoff,
    session: &str,
    agent: &str,
    errand: &str,
    tokens: &Value,
) -> super::agents::TokenStanding {
    let count = |key: &str| tokens.get(key).and_then(Value::as_u64).unwrap_or(0);
    let standing = handsoff
        .agents
        .record_tokens(super::agents::TokenUse {
            at_ms: now_ms(),
            agent: agent.to_string(),
            errand: Some(errand.to_string()),
            input: count("input"),
            output: count("output"),
            model: str_arg(tokens, "model"),
            metered: tokens
                .get("metered")
                .and_then(Value::as_bool)
                .unwrap_or(true),
        })
        .await;
    if standing.over {
        let allowance = standing.allowance.unwrap_or_default();
        handsoff
            .inbox
            .open(OpenItem {
                kind: Some(ItemKind::Approve),
                fingerprint: format!(
                    "{TOKENS_PREFIX}{}:{}",
                    agent.to_ascii_lowercase(),
                    super::agents::day_of(now_ms())
                ),
                headline: format!("Let {agent} use more tokens today?"),
                detail: Some(format!(
                    "It has used {} of today's {} tokens. Approving adds one more day's allowance for today only.",
                    standing.used_today, allowance
                )),
                values: vec![LabelledValue {
                    label: "Used today".into(),
                    value: standing.used_today.to_string(),
                }],
                errand: Some(errand.to_string()),
                agent: agent.to_string(),
                session: session.to_string(),
                remember_options: vec![Remember::Once],
                ..OpenItem::default()
            })
            .await;
    }
    standing
}

/// Fingerprint prefix of "more tokens" approvals; approving one grants the allowance.
pub const TOKENS_PREFIX: &str = "tokens:";

fn kind_of(value: &str) -> ItemKind {
    match value {
        "answer" => ItemKind::Answer,
        "sign_in" | "login" => ItemKind::SignIn,
        "permission" => ItemKind::Permission,
        "check" | "captcha" => ItemKind::Check,
        "access" => ItemKind::Access,
        "approve" | "approval" => ItemKind::Approve,
        _ => ItemKind::Other,
    }
}

async fn ask(handsoff: &Handsoff, session: &str, agent: &str, args: &Value) -> CallToolResult {
    let item_id = match str_arg(args, "requestId") {
        Some(id) => id,
        None => {
            let (Some(kind), Some(headline)) = (str_arg(args, "kind"), str_arg(args, "headline"))
            else {
                return error("juno_ask: \"kind\" and \"headline\" are required.");
            };
            let kind = kind_of(&kind);
            let site = str_arg(args, "site").map(|site| site_of(&site).unwrap_or(site));
            let errand = handsoff.errand_for_session(session).await;
            let mut values: Vec<LabelledValue> = Vec::new();
            if let Some(waiting) = str_arg(args, "whatIsWaiting") {
                values.push(LabelledValue {
                    label: "Waiting on this".into(),
                    value: waiting,
                });
            }
            if let Some(choices) = args.get("choices").and_then(Value::as_array) {
                let choices: Vec<&str> = choices.iter().filter_map(Value::as_str).collect();
                if !choices.is_empty() {
                    values.push(LabelledValue {
                        label: "Suggested".into(),
                        value: choices.join(" · "),
                    });
                }
            }
            // Questions and sign-ins are shared: the same question from two agents is one item.
            let fingerprint = match kind {
                ItemKind::Answer => format!("answer:{}", super::mission::normalise_key(&headline)),
                ItemKind::SignIn | ItemKind::Check | ItemKind::Access => {
                    format!("{kind:?}:{}", site.clone().unwrap_or_default())
                }
                _ => format!("ask:{session}:{}", super::mission::normalise_key(&headline)),
            };
            let (item, created) = handsoff
                .inbox
                .open(OpenItem {
                    kind: Some(kind),
                    fingerprint,
                    headline,
                    detail: str_arg(args, "detail"),
                    values,
                    site: site.clone(),
                    errand: errand.clone(),
                    agent: agent.to_string(),
                    session: session.to_string(),
                    remember_options: match kind {
                        ItemKind::Permission => vec![
                            Remember::Once,
                            Remember::Errand,
                            Remember::Site,
                            Remember::Always,
                        ],
                        _ => Vec::new(),
                    },
                    ..OpenItem::default()
                })
                .await;
            if created {
                let mut record =
                    AuditRecord::new(AuditEvent::ItemOpened, item.headline.clone(), "agent");
                record.site = site;
                record.agent = Some(agent.to_string());
                record.session = Some(session.to_string());
                record.errand = errand;
                record.item = Some(item.id.clone());
                handsoff.audit.record(&record);
            }
            item.id
        }
    };
    let Some(item) = handsoff.inbox.wait(&item_id, ASK_WAIT).await else {
        return text(
            json!({"status": "gone", "requestId": item_id}),
            "That request is no longer open. Ask again if you still need it.",
        );
    };
    match item.state {
        ItemState::Pending | ItemState::Later => text(
            json!({"status": "awaiting_person", "requestId": item.id}),
            "Still waiting for the person. Call juno_ask again with this requestId to keep waiting, or carry on with other work meanwhile.",
        ),
        state => {
            handsoff.inbox.consume(&item.id).await;
            let status = match state {
                ItemState::Approved => "approved",
                ItemState::Declined => "declined",
                _ => "done",
            };
            text(
                json!({"status": status, "requestId": item.id, "answer": item.answer, "remember": item.remember}),
                match state {
                    ItemState::Declined => {
                        "The person said no. Don't do it; carry on without it or stop."
                    }
                    _ if item.answer.is_some() => "The person answered. Use exactly this answer.",
                    _ => "The person has done their part. Carry on.",
                },
            )
        }
    }
}

async fn claim(handsoff: &Handsoff, session: &str, agent: &str, args: &Value) -> CallToolResult {
    let Some(key) = str_arg(args, "key") else {
        return error("juno_claim: \"key\" is required.");
    };
    let errand = handsoff.errand_for_session(session).await;
    match handsoff
        .mission
        .claim(Claim {
            label: str_arg(args, "label").unwrap_or_else(|| key.clone()),
            key,
            errand,
            session: session.to_string(),
            agent: agent.to_string(),
            claimed_ms: now_ms(),
        })
        .await
    {
        Ok(claim) => text(json!({"claimed": true, "key": claim.key}), "It's yours."),
        Err(existing) => text(
            json!({"claimed": false, "key": existing.key, "heldBy": existing.agent}),
            "Another agent already has this job. Skip it.",
        ),
    }
}

async fn done(handsoff: &Handsoff, session: &str, args: &Value) -> CallToolResult {
    let Some(summary) = str_arg(args, "summary") else {
        return error("juno_done: \"summary\" is required.");
    };
    let Some(errand) = handsoff.mission.errand_of_session(session).await else {
        return error("juno_done: you have no open errand. Report with juno_status first.");
    };
    let proof: Vec<LabelledValue> = args
        .get("proof")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(LabelledValue {
                        label: str_arg(item, "label")?,
                        value: str_arg(item, "value")?,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    handsoff
        .mission
        .update(&errand.id, |errand| {
            errand.done_summary = Some(summary);
            errand.proof.extend(proof);
        })
        .await;
    // Errand-scoped grants expire with the errand.
    if let Err(error) = handsoff.rules.end_errand(&errand.id).await {
        tracing::warn!(%error, "could not expire errand grants");
    }
    text(
        json!({"errand": errand.id, "state": "done"}),
        "Errand marked done.",
    )
}

/// Opens (or joins) an Allow item and waits a bounded chunk for it, consuming it once decided.
pub(super) async fn open_and_wait(
    handsoff: &Handsoff,
    request: OpenItem,
) -> super::allow::AllowItem {
    let (item, created) = handsoff.inbox.open(request).await;
    if created {
        let mut record = AuditRecord::new(AuditEvent::ItemOpened, item.headline.clone(), "agent");
        record.site = item.site.clone();
        record.agent = item.agents.first().cloned();
        record.session = item.sessions.first().cloned();
        record.errand = item.errand.clone();
        record.item = Some(item.id.clone());
        handsoff.audit.record(&record);
    }
    let waited = handsoff
        .inbox
        .wait(&item.id, ASK_WAIT)
        .await
        .unwrap_or(item);
    if !matches!(waited.state, ItemState::Pending | ItemState::Later) {
        handsoff.inbox.consume(&waited.id).await;
    }
    waited
}

async fn profile(handsoff: &Handsoff, session: &str, agent: &str, args: &Value) -> CallToolResult {
    use super::profile::Release;
    let site = str_arg(args, "site").map(|site| site_of(&site).unwrap_or(site));
    let errand = handsoff.errand_for_session(session).await;
    match str_arg(args, "action").as_deref() {
        Some("get") => {
            let fields: Vec<String> = args
                .get("fields")
                .and_then(Value::as_array)
                .map(|f| {
                    f.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let vault = handsoff.profile.vault().await;
            let mut shared = serde_json::Map::new();
            let mut waiting = Vec::new();
            let mut withheld = Vec::new();
            let mut missing = Vec::new();
            for field in &fields {
                match field.as_str() {
                    "workHistory" => {
                        shared.insert(field.clone(), json!(vault.profile.work_history));
                        continue;
                    }
                    "education" => {
                        shared.insert(field.clone(), json!(vault.profile.education));
                        continue;
                    }
                    "skills" => {
                        shared.insert(field.clone(), json!(vault.profile.skills));
                        continue;
                    }
                    // Forms split the name; the profile keeps one full name.
                    "firstName" | "lastName" => {
                        if let Some(full) = vault.profile.fields.get("fullName") {
                            let mut parts = full.split_whitespace();
                            let first = parts.next().unwrap_or_default().to_string();
                            let rest = parts.collect::<Vec<_>>().join(" ");
                            let value = if field == "firstName" { first } else { rest };
                            if !value.is_empty() {
                                shared.insert(field.clone(), json!(value));
                                continue;
                            }
                        }
                        missing.push(field.clone());
                        continue;
                    }
                    "cvs" => {
                        let cvs: Vec<Value> = vault
                            .profile
                            .cvs
                            .iter()
                            .map(|cv| json!({"name": cv.name, "path": cv.path, "text": cv.text}))
                            .collect();
                        shared.insert(field.clone(), json!(cvs));
                        continue;
                    }
                    _ => {}
                }
                match handsoff.profile.release(field, site.as_deref()).await {
                    Release::Share(value) => {
                        shared.insert(field.clone(), json!(value));
                    }
                    Release::Withheld => withheld.push(field.clone()),
                    Release::Missing => missing.push(field.clone()),
                    Release::NeedsPermission => {
                        let site_label = site.clone().unwrap_or_else(|| "this site".into());
                        let item = open_and_wait(
                            handsoff,
                            OpenItem {
                                kind: Some(ItemKind::Permission),
                                fingerprint: format!("share:{field}:{site_label}"),
                                headline: format!(
                                    "Share your {} with {site_label}?",
                                    super::profile::field_label(field)
                                ),
                                site: site.clone(),
                                errand: errand.clone(),
                                agent: agent.to_string(),
                                session: session.to_string(),
                                remember_options: vec![Remember::Once, Remember::Site],
                                ..OpenItem::default()
                            },
                        )
                        .await;
                        match item.state {
                            ItemState::Approved => {
                                if item.remember == Some(Remember::Site)
                                    && let Some(site) = &site
                                {
                                    let _ = handsoff.profile.grant(field, site).await;
                                }
                                if let Some(value) = vault.profile.fields.get(field) {
                                    shared.insert(field.clone(), json!(value));
                                }
                            }
                            ItemState::Declined => withheld.push(field.clone()),
                            _ => waiting.push(json!({"field": field, "requestId": item.id})),
                        }
                    }
                }
            }
            text(
                json!({"values": shared, "awaitingPerson": waiting, "withheld": withheld, "missing": missing}),
                "Use only these values. For missing ones, ask with juno_profile action \"answer\" or juno_ask; never guess. Withheld values must not be filled.",
            )
        }
        Some("answer") => {
            let Some(question) = str_arg(args, "question") else {
                return error("juno_profile answer: \"question\" is required.");
            };
            if let Some(answer) = handsoff.profile.find_answer(&question).await {
                return text(
                    json!({"status": "saved", "question": answer.question, "answer": answer.answer}),
                    "From the person's answer bank. Use exactly this answer.",
                );
            }
            let item = open_and_wait(
                handsoff,
                OpenItem {
                    kind: Some(ItemKind::Answer),
                    fingerprint: format!("answer:{}", super::profile::question_key(&question)),
                    headline: question.clone(),
                    detail: site.as_ref().map(|site| {
                        format!("Asked on {site}. Answer once; it is saved for next time.")
                    }),
                    site: site.clone(),
                    errand,
                    agent: agent.to_string(),
                    session: session.to_string(),
                    ..OpenItem::default()
                },
            )
            .await;
            match (&item.state, &item.answer) {
                (ItemState::Pending | ItemState::Later, _) => text(
                    json!({"status": "awaiting_person", "requestId": item.id}),
                    "Asked the person. Call juno_ask with this requestId to keep waiting, or carry on with other fields meanwhile.",
                ),
                (_, Some(answer)) => {
                    // Saved here as well as by the inbox route, so an answer given on any
                    // surface (the app, later the phone) reaches the bank before the agent uses it.
                    handsoff.remember_answer(&question, answer).await;
                    text(
                        json!({"status": "answered", "answer": answer}),
                        "The person answered; it is saved for next time. Use exactly this answer.",
                    )
                }
                _ => text(
                    json!({"status": "declined"}),
                    "The person chose not to answer. Leave the field empty if optional, or skip this application.",
                ),
            }
        }
        Some("learn") => learn(handsoff, agent, site, args).await,
        Some("check") => {
            let values: Vec<(String, String)> = args
                .get("values")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| Some((str_arg(item, "label")?, str_arg(item, "value")?)))
                        .collect()
                })
                .unwrap_or_default();
            let unbacked = handsoff.profile.unbacked(&values).await;
            let list: Vec<Value> = unbacked
                .iter()
                .map(|(label, value)| json!({"label": label, "value": value}))
                .collect();
            text(
                json!({"checked": values.len(), "unbacked": list}),
                if list.is_empty() {
                    "Every value traces to the person's profile or answers."
                } else {
                    "These values are not in the profile or answer bank. Unless they are drafted free text the person will review, replace them with real facts or ask."
                },
            )
        }
        _ => error("juno_profile: action must be get, answer, learn or check."),
    }
}

async fn learn(
    handsoff: &Handsoff,
    agent: &str,
    site: Option<String>,
    args: &Value,
) -> CallToolResult {
    use super::profile::{Entry, LearnOutcome, Source};
    let source = Source {
        agent: agent.to_string(),
        from: str_arg(args, "from")
            .unwrap_or_else(|| site.clone().unwrap_or_else(|| "an agent".into())),
        site,
        at_ms: super::store::now_ms(),
    };
    let entry = if let Some(job) = args.get("job") {
        serde_json::from_value(job.clone()).ok().map(Entry::Job)
    } else if let Some(school) = args.get("school") {
        serde_json::from_value(school.clone())
            .ok()
            .map(Entry::School)
    } else {
        None
    };
    let outcome = match entry {
        Some(entry) => handsoff.profile.learn_entry(entry, source).await,
        None => {
            let (Some(field), Some(value)) = (str_arg(args, "field"), str_arg(args, "value"))
            else {
                return error(
                    "juno_profile learn: give \"field\" and \"value\", or a \"job\" or \"school\".",
                );
            };
            handsoff.profile.learn(&field, &value, source).await
        }
    };
    match outcome {
        Ok(LearnOutcome::Saved { replaced, .. }) => text(
            json!({"status": "saved"}),
            if replaced {
                "Saved to the person's Vault, replacing what was there; they can undo it."
            } else {
                "Saved to the person's Vault; they can undo it."
            },
        ),
        Ok(LearnOutcome::Known) => text(json!({"status": "known"}), "The Vault already has this."),
        Ok(LearnOutcome::Sensitive) => text(
            json!({"status": "not_saved", "reason": "sensitive"}),
            "Not saved: identity numbers, money and health need the person. If you need it, ask with juno_profile action \"answer\".",
        ),
        Ok(LearnOutcome::Secret) => text(
            json!({"status": "not_saved", "reason": "secret"}),
            "Never saved: passwords, codes and card numbers stay in the browser's own stores.",
        ),
        Err(failure) => error(format!("juno_profile learn: {failure}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::handsoff::store::JsonStore;

    /// Every listed tool is routed: none falls through to "Unknown Juno tool".
    #[tokio::test]
    async fn every_listed_tool_is_dispatched() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let handsoff = Handsoff::with_store(JsonStore::at(dir.path().to_path_buf()));
        for tool in tools() {
            assert!(is_tool(&tool.name));
            let result = call(&handsoff, "s1", "Claude", &tool.name, &json!({}), None).await;
            let text = format!("{:?}", result.content);
            assert!(
                !text.contains("Unknown Juno tool"),
                "{} is not routed",
                tool.name
            );
        }
        Ok(())
    }
}
