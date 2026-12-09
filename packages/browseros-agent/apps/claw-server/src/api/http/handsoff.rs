//! Juno's cockpit API: the Allow inbox, mission control, standing rules and the consent audit.
//!
//! Only the cockpit (a page served by the browser itself, on loopback) calls these; there is no
//! MCP route to them, which is what keeps an agent from approving its own held actions.

use crate::{
    AppState,
    ids::SessionId,
    services::handsoff::{
        allow::{AllowItem, DecisionAction, ItemDecision, ItemKind, Remember},
        audit::{AuditEvent, AuditRecord},
        classify::ActionKind,
        rules::{Effect, Rule, RuleAction, RuleSource, Scope},
        store::now_ms,
    },
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
};
use futures_util::Stream;
use serde::Deserialize;
use serde_json::{Value, json};
use std::convert::Infallible;

/// Prefix of Allow-item ids that stand for BrowserOS's own human-help requests, so both show in
/// one queue and resolve through one button.
const HELP_PREFIX: &str = "help:";

/// BrowserOS human-help requests, shown as Allow items.
async fn help_items(state: &AppState) -> Vec<AllowItem> {
    let mut items = Vec::new();
    for session in state.sessions.snapshot().await {
        let Some(request) = state.help.snapshot(session.id(), None, None, None).await else {
            continue;
        };
        let kind = match request.kind {
            Some(claw_api::models::HelpRequestKind::Login) => ItemKind::SignIn,
            Some(claw_api::models::HelpRequestKind::Captcha) => ItemKind::Check,
            Some(claw_api::models::HelpRequestKind::Approval) => ItemKind::Approve,
            _ => ItemKind::Other,
        };
        let site = request
            .url
            .as_deref()
            .and_then(crate::services::handsoff::store::site_of);
        items.push(AllowItem {
            id: format!("{HELP_PREFIX}{}", session.id().as_str()),
            kind,
            lane: kind.lane(),
            headline: request.reason.clone(),
            detail: request.details.clone(),
            values: Vec::new(),
            cannot_undo: None,
            site,
            errand: None,
            agents: vec![session.agent().label().to_string()],
            sessions: vec![session.id().as_str().to_string()],
            waiting_count: 1,
            page: None,
            browser_tab_id: Some(request.browser_tab_id),
            url: request.url.clone(),
            title: request.title.clone(),
            target: None,
            remember_options: Vec::new(),
            main_action: kind.main_action().to_string(),
            created_ms: request.requested_at,
            expires_ms: i64::MAX,
            state: crate::services::handsoff::allow::ItemState::Pending,
            decided_ms: None,
            remember: None,
            answer: None,
            fingerprint: String::new(),
        });
    }
    items
}

/// GET /api/v1/handsoff/allow
pub(super) async fn allow_list(State(state): State<AppState>) -> Json<Value> {
    let mut groups = state.handsoff.inbox.groups().await;
    for item in help_items(&state).await {
        match groups.iter_mut().find(|group| group.kind == item.kind) {
            Some(group) => {
                group.items.push(item);
                group.count += 1;
            }
            None => groups.push(crate::services::handsoff::allow::ItemGroup {
                kind: item.kind,
                count: 1,
                summary: format!("1 request: {}", item.site.clone().unwrap_or_default()),
                batchable: false,
                items: vec![item],
            }),
        }
    }
    // The badge counts what needs the person now: not "Later", never an update.
    let needs_you = groups
        .iter()
        .flat_map(|group| &group.items)
        .filter(|item| {
            item.state == crate::services::handsoff::allow::ItemState::Pending
                && item.lane != crate::services::handsoff::allow::Lane::Updates
        })
        .count();
    Json(json!({ "needsYou": needs_you, "groups": groups }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BatchDecision {
    ids: Vec<String>,
    #[serde(flatten)]
    decision: ItemDecision,
}

async fn decide_one(state: &AppState, id: &str, decision: &ItemDecision) -> Option<Value> {
    if let Some(session) = id.strip_prefix(HELP_PREFIX) {
        let resolved = state
            .help
            .resolve(
                &SessionId::new(session.to_string()),
                decision.answer.clone(),
            )
            .await;
        return resolved.then(|| json!({"id": id, "resolved": true}));
    }
    let item = state.handsoff.decide(id, decision).await?;
    // A remembered permission becomes a standing rule, so it shows on the ledger.
    if item.kind == ItemKind::Permission && decision.action == DecisionAction::Approve {
        let offered = decision
            .remember
            .filter(|choice| item.remember_options.contains(choice));
        let scope = match (offered, &item.site, &item.errand) {
            (Some(Remember::Agent), _, _) => item.agents.first().map(|agent| Scope::Agent {
                agent: agent.clone(),
            }),
            (Some(Remember::Site), Some(site), _) => Some(Scope::Site { site: site.clone() }),
            (Some(Remember::Errand), _, Some(errand)) => Some(Scope::Errand {
                errand: errand.clone(),
            }),
            (Some(Remember::Always), _, _) => Some(Scope::All),
            _ => None,
        };
        if let Some(scope) = scope {
            let rule = Rule {
                id: format!("permission-{}", ulid::Ulid::new()),
                scope,
                action: RuleAction::Kind(ActionKind::Navigate),
                effect: Effect::Allow,
                label: format!("{} (allowed, remembered)", item.headline),
                source: RuleSource::Remembered,
                created_ms: now_ms(),
                expires_ms: None,
            };
            if let Err(error) = state.handsoff.rules.upsert(rule).await {
                tracing::warn!(%error, "could not remember a permission");
            }
        }
    }
    // A new answer goes to the answer bank so the question is never asked again.
    if item.kind == ItemKind::Answer
        && let Some(answer) = &item.answer
    {
        state.handsoff.remember_answer(&item.headline, answer).await;
    }
    let mut record = AuditRecord::new(
        AuditEvent::ItemDecided,
        format!("{} ({:?})", item.headline, decision.action),
        "person",
    );
    record.site = item.site.clone();
    record.errand = item.errand.clone();
    record.item = Some(item.id.clone());
    state.handsoff.audit.record(&record);
    Some(serde_json::to_value(&item).unwrap_or(Value::Null))
}

/// POST /api/v1/handsoff/allow/{id}
pub(super) async fn allow_decide(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(decision): Json<ItemDecision>,
) -> Result<Json<Value>, StatusCode> {
    decide_one(&state, &id, &decision)
        .await
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

/// POST /api/v1/handsoff/allow/batch: "Approve all 5". Checks and sign-ins are refused here,
/// because a person has to do those one by one.
pub(super) async fn allow_batch(
    State(state): State<AppState>,
    Json(batch): Json<BatchDecision>,
) -> Json<Value> {
    let mut decided = Vec::new();
    for id in &batch.ids {
        if let Some(item) = state.handsoff.inbox.get(id).await
            && item.kind.needs_hands()
            && batch.decision.action == DecisionAction::Approve
        {
            continue;
        }
        if let Some(value) = decide_one(&state, id, &batch.decision).await {
            decided.push(value);
        }
    }
    Json(json!({ "decided": decided }))
}

/// GET /api/v1/handsoff/events: re-read the inbox and mission control when this fires.
pub(super) async fn events(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let changes = state.handsoff.inbox.subscribe();
    let stream = futures_util::stream::unfold((changes, true), |(mut changes, first)| async move {
        if !first && changes.changed().await.is_err() {
            return None;
        }
        let version = *changes.borrow_and_update();
        let event = Event::default()
            .event("allow")
            .data(json!({ "version": version }).to_string());
        Some((Ok(event), (changes, false)))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

/// GET /api/v1/handsoff/mission: one card per errand, plus the inbox count for the header.
pub(super) async fn mission(State(state): State<AppState>) -> Json<Value> {
    let items = state.handsoff.inbox.items().await;
    let cards = state.handsoff.mission.cards(&items).await;
    let help = help_items(&state).await.len();
    Json(json!({
        "needsYou": state.handsoff.inbox.needs_you_count().await + help,
        "errands": cards,
        "claims": state.handsoff.mission.claims().await,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ErrandAction {
    action: String,
    #[serde(default)]
    redirect: Option<String>,
    #[serde(default)]
    max_actions: Option<u32>,
    #[serde(default)]
    max_minutes: Option<u32>,
}

/// POST /api/v1/handsoff/errands/{id}: pause, resume, stop, redirect, change the budget, or
/// remove an errand that has ended.
pub(super) async fn errand_action(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ErrandAction>,
) -> Result<Json<Value>, StatusCode> {
    if body.action == "remove" {
        // Only an errand that has ended can leave Home; a live one must be stopped first.
        return if state.handsoff.mission.remove(&id).await {
            Ok(Json(json!({ "removed": id })))
        } else if state.handsoff.mission.get(&id).await.is_some() {
            Err(StatusCode::CONFLICT)
        } else {
            Err(StatusCode::NOT_FOUND)
        };
    }
    let errand = state
        .handsoff
        .mission
        .update(&id, |errand| match body.action.as_str() {
            "pause" => errand.paused = true,
            "resume" => {
                errand.paused = false;
                errand.stopped_reason = None;
            }
            "stop" => errand.stopped_reason = Some("Stopped by you".into()),
            "redirect" => errand.redirect = body.redirect.clone(),
            "budget" => {
                if let Some(max) = body.max_actions {
                    errand.budget.max_actions = max;
                }
                if let Some(max) = body.max_minutes {
                    errand.budget.max_minutes = max;
                }
            }
            _ => {}
        })
        .await
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(serde_json::to_value(errand).unwrap_or(Value::Null)))
}

/// POST /api/v1/handsoff/stop-all: the one button that stops every agent.
pub(super) async fn stop_all(State(state): State<AppState>) -> Json<Value> {
    let stopped = state.handsoff.mission.stop_all("Stopped by you").await;
    Json(json!({ "stopped": stopped }))
}

/// GET /api/v1/handsoff/rules
pub(super) async fn rules(State(state): State<AppState>) -> Json<Value> {
    let kinds: Vec<Value> = ActionKind::ALL
        .iter()
        .map(|kind| json!({"kind": kind, "label": kind.label(), "irreversible": kind.irreversible()}))
        .collect();
    Json(json!({ "rules": state.handsoff.rules.list().await, "kinds": kinds }))
}

/// POST /api/v1/handsoff/rules: add or replace a rule. The person's own rules are always
/// `source: person`, whatever the body says.
pub(super) async fn upsert_rule(
    State(state): State<AppState>,
    Json(mut rule): Json<Rule>,
) -> Result<Json<Value>, StatusCode> {
    if rule.id.trim().is_empty() {
        rule.id = format!("rule-{}", ulid::Ulid::new());
    }
    if rule.source != RuleSource::Default {
        rule.source = RuleSource::Person;
    }
    if rule.created_ms == 0 {
        rule.created_ms = now_ms();
    }
    state
        .handsoff
        .rules
        .upsert(rule.clone())
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    state.handsoff.audit.record(&AuditRecord::new(
        AuditEvent::RuleChanged,
        format!("Rule set: {}", rule.label),
        "person",
    ));
    Ok(Json(serde_json::to_value(rule).unwrap_or(Value::Null)))
}

/// DELETE /api/v1/handsoff/rules/{id}: revoke in one click.
pub(super) async fn delete_rule(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, StatusCode> {
    let removed = state
        .handsoff
        .rules
        .remove(&id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if !removed {
        return Err(StatusCode::NOT_FOUND);
    }
    state.handsoff.audit.record(&AuditRecord::new(
        AuditEvent::RuleChanged,
        format!("Rule revoked: {id}"),
        "person",
    ));
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(super) struct AuditQuery {
    limit: Option<usize>,
}

/// GET /api/v1/handsoff/audit
pub(super) async fn audit(
    State(state): State<AppState>,
    Query(query): Query<AuditQuery>,
) -> Json<Value> {
    let limit = query.limit.unwrap_or(200).min(2000);
    Json(json!({ "records": state.handsoff.audit.recent(limit) }))
}

/// GET /api/v1/handsoff/profile: the whole vault, for the cockpit's Profile screen.
pub(super) async fn profile(State(state): State<AppState>) -> Json<Value> {
    Json(serde_json::to_value(state.handsoff.profile.vault().await).unwrap_or(Value::Null))
}

/// PUT /api/v1/handsoff/profile
pub(super) async fn put_profile(
    State(state): State<AppState>,
    Json(vault): Json<crate::services::handsoff::profile::Vault>,
) -> Result<Json<Value>, StatusCode> {
    state
        .handsoff
        .profile
        .replace(vault)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({"saved": true})))
}

#[derive(serde::Deserialize)]
pub(super) struct LearnedAction {
    action: String,
}

/// POST /api/v1/handsoff/profile/learned/{id}: keep or undo something an agent saved to the Vault.
pub(super) async fn learned_action(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<LearnedAction>,
) -> Result<Json<Value>, StatusCode> {
    let profile = &state.handsoff.profile;
    let found = match body.action.as_str() {
        "undo" => profile.undo(&id).await,
        "keep" => profile.keep(&id).await,
        _ => return Err(StatusCode::BAD_REQUEST),
    }
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if found {
        Ok(Json(json!({ "done": body.action })))
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

/// GET /api/v1/handsoff/accounts: the account registry and its sign-up settings.
pub(super) async fn accounts(State(state): State<AppState>) -> Json<Value> {
    Json(serde_json::to_value(state.handsoff.accounts.registry().await).unwrap_or(Value::Null))
}

/// GET /api/v1/handsoff/memory: what agents noted for next time.
pub(super) async fn memory(State(state): State<AppState>) -> Json<Value> {
    let mut notes = state.handsoff.memory.list().await;
    notes.reverse();
    Json(json!({"notes": notes}))
}

/// DELETE /api/v1/handsoff/memory/{id}: the person deletes a note.
pub(super) async fn memory_forget(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> StatusCode {
    if state.handsoff.memory.forget(&id, None).await {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}

/// GET /api/v1/handsoff/browser-profiles: the browser's profiles, and which agents and errands
/// the person gave one of them.
pub(super) async fn browser_profiles(State(state): State<AppState>) -> Json<Value> {
    let (profiles, error) = match wallet_view(&state).await {
        Some(view) => match view.list_profiles().await {
            Ok(profiles) => (
                profiles
                    .into_iter()
                    .map(|profile| {
                        json!({"id": profile.browser_profile_id, "name": profile.name,
                               "directory": profile.directory, "loaded": profile.loaded})
                    })
                    .collect::<Vec<_>>(),
                None,
            ),
            Err(error) => (Vec::new(), Some(error.to_string())),
        },
        None => (Vec::new(), Some("The browser isn't running.".to_string())),
    };
    let assignments = &state.handsoff.browser_profiles;
    Json(json!({
        "profiles": profiles,
        "error": error,
        "agents": assignments.agents().await,
        "errands": assignments.errands().await,
    }))
}

#[derive(Deserialize)]
pub(super) struct ProfileAssignment {
    agent: Option<String>,
    errand: Option<String>,
    /// `null` returns the agent or errand to the person's own Default profile.
    profile: Option<crate::services::handsoff::agent_profiles::AssignedProfile>,
}

/// POST /api/v1/handsoff/browser-profiles: the person gives an agent or errand its own profile.
pub(super) async fn assign_browser_profile(
    State(state): State<AppState>,
    Json(body): Json<ProfileAssignment>,
) -> Result<StatusCode, (StatusCode, Json<Value>)> {
    use crate::services::handsoff::agent_profiles::Subject;
    let subject = match (body.agent, body.errand) {
        (Some(agent), None) => Subject::Agent(agent),
        (None, Some(errand)) => Subject::Errand(errand),
        _ => {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "Name one agent or one errand."})),
            ));
        }
    };
    let (who, agent) = match &subject {
        Subject::Agent(name) => (name.clone(), Some(name.clone())),
        Subject::Errand(id) => (format!("errand {id}"), None),
    };
    let to = body.profile.as_ref().map_or_else(
        || "your own profile".to_string(),
        |profile| format!("profile \"{}\"", profile.name),
    );
    state
        .handsoff
        .browser_profiles
        .set(&subject, body.profile)
        .await;
    let mut audit = AuditRecord::new(
        AuditEvent::RuleChanged,
        format!("{who} now works in {to}"),
        "person",
    );
    audit.agent = agent;
    state.handsoff.audit.record(&audit);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub(super) struct StepsQuery {
    limit: Option<usize>,
    errand: Option<String>,
    agent: Option<String>,
    /// One task's steps (a session id from History).
    session: Option<String>,
}

/// GET /api/v1/handsoff/steps: each step agents took, newest first, with its reason.
pub(super) async fn steps(
    State(state): State<AppState>,
    Query(query): Query<StepsQuery>,
) -> Json<Value> {
    let limit = query.limit.unwrap_or(100).min(500);
    let steps = match query.session.as_deref() {
        Some(session) => state.handsoff.steps.for_session(session, limit),
        None => state
            .handsoff
            .steps
            .recent(limit, query.errand.as_deref(), query.agent.as_deref()),
    };
    Json(json!({ "steps": steps }))
}

#[derive(Deserialize, Default)]
pub(super) struct StepShow {
    #[serde(default)]
    activate: bool,
}

/// POST /api/v1/handsoff/steps/{id}/show: rings the element a step touched in its tab, with the
/// agent's reason beside it. `activate` brings the tab forward (a click); hover only draws.
pub(super) async fn step_show(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<StepShow>>,
) -> Result<Json<Value>, StatusCode> {
    let step = state.handsoff.steps.get(&id).ok_or(StatusCode::NOT_FOUND)?;
    let Some(browser) = state.browser.session().await else {
        return Ok(Json(
            json!({"shown": "no_tab", "error": "The browser isn't connected."}),
        ));
    };
    let activate = body.is_some_and(|Json(body)| body.activate);
    let hint = match &step.why {
        Some(why) => format!("{}: {why}", step.agent),
        None => format!("{} acted here", step.agent),
    };
    let target = step.element.clone().unwrap_or_default();
    let shown = match crate::services::handsoff::spotlight::show_target(
        &browser,
        step.page,
        step.tab_id,
        &target,
        &hint,
        activate,
    )
    .await
    {
        crate::services::handsoff::spotlight::ShowOutcome::Pointed => "pointed",
        crate::services::handsoff::spotlight::ShowOutcome::TabOnly => "tab",
        crate::services::handsoff::spotlight::ShowOutcome::NoTab => "no_tab",
    };
    Ok(Json(json!({"shown": shown})))
}

/// GET /api/v1/handsoff/proofs: proof of every irreversible step, newest first.
pub(super) async fn proofs(State(state): State<AppState>) -> Json<Value> {
    let proofs = state.handsoff.proofs.list().await;
    Json(json!({"proofs": proofs.into_iter().take(200).collect::<Vec<_>>()}))
}

/// GET /api/v1/handsoff/proofs/{id}/screenshot: the page after the step, kept on this computer.
pub(super) async fn proof_screenshot(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let Some(name) = state
        .handsoff
        .proofs
        .get(&id)
        .await
        .and_then(|proof| proof.screenshot)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(bytes) = tokio::fs::read(state.handsoff.proofs.screenshot_path(&name)).await else {
        return StatusCode::GONE.into_response();
    };
    ([(axum::http::header::CONTENT_TYPE, "image/jpeg")], bytes).into_response()
}

#[derive(Deserialize)]
pub(super) struct UndoAsk {
    note: Option<String>,
}

/// POST /api/v1/handsoff/proofs/{id}/undo: the person asks an agent to undo a step.
pub(super) async fn proof_undo(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<UndoAsk>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let note = body
        .note
        .map(|note| note.trim().to_string())
        .filter(|note| !note.is_empty());
    let proof = state
        .handsoff
        .proofs
        .ask_undo(&id, note)
        .await
        .map_err(|reason| (StatusCode::CONFLICT, Json(json!({"error": reason}))))?;
    let mut record = AuditRecord::new(
        AuditEvent::UndoAsked,
        format!("Undo asked: {}", proof.action),
        "person",
    );
    record.site = proof.site.clone();
    record.errand = proof.errand.clone();
    state.handsoff.audit.record(&record);
    Ok(Json(json!({"proof": proof})))
}

/// GET /api/v1/handsoff/calendar: everything on Juno's calendar that hasn't ended.
pub(super) async fn calendar(State(state): State<AppState>) -> Json<Value> {
    let events = state.handsoff.calendar.upcoming(now_ms(), 200).await;
    let events: Vec<Value> = events
        .into_iter()
        .map(|event| {
            let when = event.when();
            let mut value = serde_json::to_value(&event).unwrap_or(Value::Null);
            value["when"] = Value::String(when);
            value
        })
        .collect();
    Json(json!({"events": events}))
}

#[derive(Deserialize)]
pub(super) struct NewCalendarEvent {
    title: String,
    kind: Option<String>,
    start: String,
    end: String,
    place: Option<String>,
}

/// POST /api/v1/handsoff/calendar: the person blocks out time (or adds an event of their own).
pub(super) async fn calendar_add(
    State(state): State<AppState>,
    Json(body): Json<NewCalendarEvent>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    use crate::services::handsoff::calendar::{EventKind, NewEvent};
    // Errors carry {"error": ...} so the app can show the server's own words.
    let refuse = |reason: &str| (StatusCode::BAD_REQUEST, Json(json!({"error": reason})));
    let parse = |value: &str| {
        chrono::DateTime::parse_from_rfc3339(value).map_err(|_| refuse("Times must be ISO 8601."))
    };
    let event = state
        .handsoff
        .calendar
        .add(NewEvent {
            title: body.title,
            kind: body
                .kind
                .as_deref()
                .and_then(EventKind::parse)
                .unwrap_or(EventKind::Busy),
            start: parse(&body.start)?,
            end: parse(&body.end)?,
            place: body.place,
            agent: None,
            errand: None,
            job: None,
        })
        .await
        .map_err(|reason| refuse(&reason))?;
    Ok(Json(json!({"event": event})))
}

/// DELETE /api/v1/handsoff/calendar/{id}: the person removes any event.
pub(super) async fn calendar_remove(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> StatusCode {
    if state.handsoff.calendar.remove(&id, None).await.is_some() {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}

/// GET /api/v1/handsoff/calendar/{id}/ics: the event for the person's own calendar app.
pub(super) async fn calendar_ics(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let Some(event) = state.handsoff.calendar.get(&id).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let name = event
        .title
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-')
        .collect::<String>();
    (
        [
            (
                axum::http::header::CONTENT_TYPE,
                "text/calendar; charset=utf-8".to_string(),
            ),
            (
                axum::http::header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}.ics\"", name.trim()),
            ),
        ],
        crate::services::handsoff::calendar::ics(&event),
    )
        .into_response()
}

/// GET /api/v1/handsoff/watches: pages and reminders Juno keeps for agents.
pub(super) async fn watches(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"watches": state.handsoff.watches.list().await}))
}

#[derive(Deserialize)]
pub(super) struct WatchChange {
    active: bool,
}

/// POST /api/v1/handsoff/watches/{id}: the person stops or restarts a watch.
pub(super) async fn watch_change(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(change): Json<WatchChange>,
) -> (StatusCode, Json<Value>) {
    match state
        .handsoff
        .watches
        .set_active(&id, change.active, None)
        .await
    {
        Some(watch) => (StatusCode::OK, Json(json!({"watch": watch}))),
        None => (StatusCode::NOT_FOUND, Json(json!({"error": "no_watch"}))),
    }
}

/// GET /api/v1/handsoff/settings/changes: settings agents changed with the person's approval.
pub(super) async fn setting_changes(State(state): State<AppState>) -> Json<Value> {
    let mut changes = state.handsoff.settings.log().await;
    changes.reverse();
    Json(json!({"changes": changes}))
}

/// POST /api/v1/handsoff/settings/{id}/undo: the person undoes a change.
pub(super) async fn setting_undo(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> (StatusCode, Json<Value>) {
    let browser = wallet_view(&state).await;
    match crate::services::handsoff::settings::undo(&state.handsoff, &id, browser.as_ref()).await {
        Ok(record) => {
            let mut audit = AuditRecord::new(
                AuditEvent::SettingUndone,
                format!("{}: back to {}", record.setting, record.from),
                "person",
            );
            audit.agent = Some(record.agent.clone());
            audit.rule = Some(record.id.clone());
            state.handsoff.audit.record(&audit);
            (
                StatusCode::OK,
                Json(json!({"undone": true, "change": record})),
            )
        }
        Err(message) => (
            StatusCode::CONFLICT,
            Json(json!({"error": "not_undone", "message": message})),
        ),
    }
}

/// GET /api/v1/handsoff/files: the person's file shelf (written documents and downloads).
pub(super) async fn files(State(state): State<AppState>) -> Json<Value> {
    Json(json!({"files": state.handsoff.files.list().await}))
}

/// GET /api/v1/handsoff/files/{id}: the file itself, so the person can open a document an agent
/// wrote before approving its upload. Serves only shelf files, never an arbitrary path.
pub(super) async fn file_content(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let Some(file) = state.handsoff.files.get(&id).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(bytes) = tokio::fs::read(&file.path).await else {
        return StatusCode::GONE.into_response();
    };
    let kind = if file.name.to_ascii_lowercase().ends_with(".pdf") {
        "application/pdf"
    } else {
        "application/octet-stream"
    };
    let disposition = format!("inline; filename=\"{}\"", file.name.replace('"', ""));
    (
        [
            (axum::http::header::CONTENT_TYPE, kind.to_string()),
            (axum::http::header::CONTENT_DISPOSITION, disposition),
        ],
        bytes,
    )
        .into_response()
}

/// PUT /api/v1/handsoff/accounts/settings: sign-up caps, the alias provider, per-site limits.
pub(super) async fn put_account_settings(
    State(state): State<AppState>,
    Json(settings): Json<crate::services::handsoff::accounts::Settings>,
) -> Json<Value> {
    state.handsoff.accounts.set_settings(settings).await;
    Json(json!({"saved": true}))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AccountChange {
    /// Clean-up for an agent to do; `null` withdraws it.
    #[serde(default)]
    request: Option<crate::services::handsoff::accounts::AccountRequest>,
    /// Set directly by the person, e.g. "closed" after closing it themselves.
    #[serde(default)]
    status: Option<crate::services::handsoff::accounts::AccountStatus>,
}

/// POST /api/v1/handsoff/accounts/{id}: the person asks for clean-up or corrects a status.
/// Requests show up for agents through `juno_accounts action=requests`.
pub(super) async fn account_change(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<AccountChange>,
) -> Result<Json<Value>, StatusCode> {
    let note = match (&body.request, &body.status) {
        (Some(request), _) => format!("You asked: {}", request.label()),
        (None, Some(status)) => format!("You marked it {}", status.label()),
        (None, None) => "You withdrew the request".to_string(),
    };
    let account = state
        .handsoff
        .accounts
        .update(&id, |account| {
            account.request = body.request;
            if let Some(status) = body.status {
                account.status = status;
            }
            account
                .history
                .push(crate::services::handsoff::accounts::HistoryNote {
                    at_ms: now_ms(),
                    note: note.clone(),
                });
        })
        .await
        .ok_or(StatusCode::NOT_FOUND)?;
    let mut record = AuditRecord::new(AuditEvent::AccountChanged, note, "person");
    record.site = Some(account.site.clone());
    state.handsoff.audit.record(&record);
    Ok(Json(serde_json::to_value(account).unwrap_or(Value::Null)))
}

/// GET /api/v1/handsoff/jobs: the pipeline, after applying any decisions made in the inbox.
pub(super) async fn jobs(State(state): State<AppState>) -> Json<Value> {
    crate::services::handsoff::jobs_tool::settle(&state.handsoff).await;
    Json(serde_json::to_value(state.handsoff.jobs.pipeline().await).unwrap_or(Value::Null))
}

/// PUT /api/v1/handsoff/jobs/pacing
pub(super) async fn put_job_pacing(
    State(state): State<AppState>,
    Json(pacing): Json<crate::services::handsoff::jobs::Pacing>,
) -> Json<Value> {
    state.handsoff.jobs.set_pacing(pacing).await;
    Json(json!({"saved": true}))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct JobAction {
    /// shortlist, skip, approve (the review card), request_changes, interview, closed.
    action: String,
    #[serde(default)]
    note: Option<String>,
}

/// POST /api/v1/handsoff/jobs/{key}: the person's decision on one job from the Jobs screen.
/// Shortlist and review decisions go through the job's Allow item when it has one, so a waiting
/// agent wakes exactly as if the person had used the inbox.
pub(super) async fn job_action(
    State(state): State<AppState>,
    Path(key): Path<String>,
    Json(body): Json<JobAction>,
) -> Result<Json<Value>, StatusCode> {
    use crate::services::handsoff::jobs::Stage;
    let handsoff = &state.handsoff;
    let job = handsoff.jobs.get(&key).await.ok_or(StatusCode::NOT_FOUND)?;
    let note = body.note.clone().filter(|note| !note.trim().is_empty());
    let (stage, label) = match (body.action.as_str(), job.stage) {
        ("shortlist", Stage::Proposed | Stage::Skipped) => (
            Stage::Shortlisted,
            "You approved it for the shortlist".to_string(),
        ),
        ("skip", _) => (Stage::Skipped, "You skipped it".to_string()),
        ("approve", Stage::ReadyForReview) => {
            (Stage::Approved, "You approved the application".to_string())
        }
        ("request_changes", Stage::ReadyForReview | Stage::Approved) => (
            Stage::Drafting,
            note.as_ref().map_or_else(
                || "You asked for changes".to_string(),
                |note| format!("You asked for changes: {note}"),
            ),
        ),
        ("interview", _) => (
            Stage::Interview,
            note.clone().unwrap_or_else(|| "Interview".into()),
        ),
        ("closed", _) => (
            Stage::Closed,
            note.clone().unwrap_or_else(|| "Closed".into()),
        ),
        _ => return Err(StatusCode::CONFLICT),
    };
    let item = job.item.clone();
    // A review card decided here also decides its inbox item, waking the agent.
    if let Some(item) = &item
        && job.stage == Stage::ReadyForReview
        && matches!(body.action.as_str(), "approve" | "request_changes")
    {
        let decision = ItemDecision {
            action: if body.action == "approve" {
                DecisionAction::Approve
            } else {
                DecisionAction::Decline
            },
            remember: None,
            answer: note.clone(),
        };
        handsoff.inbox.decide(item, &decision).await;
    }
    let moved = handsoff.jobs.move_to(&key, stage, label.clone()).await;
    handsoff.jobs.update(&key, |job| job.item = None).await;
    // A shortlist item covering several jobs is done once the person has decided them all.
    if let Some(item) = &item
        && job.stage == Stage::Proposed
        && handsoff.jobs.by_item(item).await.is_empty()
    {
        let done = ItemDecision {
            action: DecisionAction::Done,
            remember: None,
            answer: None,
        };
        handsoff.inbox.decide(item, &done).await;
    }
    let mut record = AuditRecord::new(
        AuditEvent::ItemDecided,
        format!("{label} ({} · {})", job.company, job.title),
        "person",
    );
    record.site = Some(job.site.clone());
    record.item = item;
    handsoff.audit.record(&record);
    Ok(Json(serde_json::to_value(moved).unwrap_or(Value::Null)))
}

/// POST /api/v1/handsoff/allow/{id}/show: brings the item's tab forward and points at the exact
/// control it is about (show, don't tell). Never decides the item.
pub(super) async fn allow_show(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, StatusCode> {
    let item = state
        .handsoff
        .inbox
        .get(&id)
        .await
        .ok_or(StatusCode::NOT_FOUND)?;
    let Some(browser) = state.browser.session().await else {
        return Ok(Json(
            json!({"shown": "no_tab", "error": "The browser isn't connected."}),
        ));
    };
    let shown = match crate::services::handsoff::spotlight::show(&browser, &item).await {
        crate::services::handsoff::spotlight::ShowOutcome::Pointed => "pointed",
        crate::services::handsoff::spotlight::ShowOutcome::TabOnly => "tab",
        crate::services::handsoff::spotlight::ShowOutcome::NoTab => "no_tab",
    };
    Ok(Json(json!({"shown": shown})))
}

/// GET /api/v1/handsoff/agents: the roster (sub-agent tree, pause state, token spend and
/// allowance today) and the latest token reports for the Spending page.
pub(super) async fn agents(State(state): State<AppState>) -> Json<Value> {
    let agents = &state.handsoff.agents;
    Json(json!({
        "agents": agents.roster().await,
        "ledger": agents.ledger(200).await,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AgentChange {
    action: String,
    #[serde(default)]
    tokens_per_day: Option<u64>,
}

/// POST /api/v1/handsoff/agents/{name}: pause, resume, remove, restore, or set the daily token
/// allowance (`action: "limits"`, `tokensPerDay`; null for no limit of its own).
pub(super) async fn agent_change(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(change): Json<AgentChange>,
) -> Result<Json<Value>, StatusCode> {
    let action = change.action.clone();
    let record = state
        .handsoff
        .agents
        .update(&name, |agent| match action.as_str() {
            "pause" => agent.paused = true,
            "resume" => agent.paused = false,
            "remove" => agent.removed = true,
            "restore" => agent.removed = false,
            "limits" => agent.limits.per_day = change.tokens_per_day,
            _ => {}
        })
        .await
        .ok_or(StatusCode::NOT_FOUND)?;
    let mut audit = AuditRecord::new(
        AuditEvent::RuleChanged,
        format!("Agent {}: {}", record.name, change.action),
        "person",
    );
    audit.agent = Some(record.name.clone());
    state.handsoff.audit.record(&audit);
    Ok(Json(serde_json::to_value(record).unwrap_or(Value::Null)))
}

/// The browser's default-profile view, for the Wallet screen's card list and adds.
async fn wallet_view(state: &AppState) -> Option<browseros_core::BrowserView> {
    let browser = state.browser.session().await?;
    Some(
        browseros_core::BrowserView::capture_withholding(
            browser,
            None,
            None,
            false,
            state.withheld_features(),
        )
        .await,
    )
}

/// GET /api/v1/handsoff/wallet: saved cards (metadata only), spending limits and payments.
pub(super) async fn wallet(State(state): State<AppState>) -> Json<Value> {
    let ledger = state.handsoff.payments.ledger().await;
    let (cards, cards_error) = match wallet_view(&state).await {
        Some(view) => match view.list_payment_cards(None).await {
            Ok(inventory) => (
                serde_json::to_value(inventory.cards).unwrap_or(Value::Null),
                None,
            ),
            Err(failure) => (json!([]), Some(failure.message)),
        },
        None => (json!([]), Some("The browser isn't connected.")),
    };
    Json(json!({
        "cards": cards,
        "cardsError": cards_error,
        "limits": ledger.limits,
        "payments": ledger.payments,
    }))
}

/// PUT /api/v1/handsoff/wallet/limits
pub(super) async fn put_wallet_limits(
    State(state): State<AppState>,
    Json(limits): Json<crate::services::handsoff::payments::Limits>,
) -> Json<Value> {
    state.handsoff.payments.set_limits(limits).await;
    Json(json!({"saved": true}))
}

// No Debug: card data must never reach a log line or error message.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct NewCard {
    number: String,
    expiry_month: u32,
    expiry_year: u32,
    #[serde(default)]
    name: Option<String>,
}

/// POST /api/v1/handsoff/wallet/cards: the person adds a card from the Wallet screen. It goes
/// straight into the browser's own encrypted card store; Juno keeps nothing, and the security
/// code is never stored (the shop asks for it, and the person types it).
pub(super) async fn add_wallet_card(
    State(state): State<AppState>,
    Json(card): Json<NewCard>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let view = wallet_view(&state).await.ok_or((
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({"error": "The browser isn't connected."})),
    ))?;
    let outcome = view
        .add_payment_card(
            None,
            browseros_core::payment_cards::SuppliedCard {
                number: card.number,
                expiry_month: card.expiry_month,
                expiry_year: card.expiry_year,
                name: card.name,
                cvc: None,
            },
        )
        .await
        .map_err(|failure| {
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"error": failure.message, "code": failure.code})),
            )
        })?;
    let record = AuditRecord::new(
        AuditEvent::PaymentChanged,
        format!(
            "Card {} ·· {} saved in the browser",
            outcome.card.network, outcome.card.last_four
        ),
        "person",
    );
    state.handsoff.audit.record(&record);
    Ok(Json(
        serde_json::to_value(outcome.card).unwrap_or(Value::Null),
    ))
}
