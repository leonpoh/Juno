//! `juno_calendar`: the agent's side of the calendar (see `calendar.rs`).
//!
//! An agent can ask for free slots and propose a hold; a hold reaches the calendar only once the
//! person approves its card, which shows any clash. Agents see their own holds by title and
//! everything else as "Busy", so the person's own plans never reach the model.

use super::{
    Handsoff,
    allow::{ItemKind, ItemState, LabelledValue, OpenItem, Remember},
    audit::{AuditEvent, AuditRecord},
    calendar::{EventKind, FreeQuery, NewEvent},
    jobs::Stage,
    store::now_ms,
    tools::{error, open_and_wait, schema, str_arg, text},
};
use chrono::{DateTime, Duration, FixedOffset};
use rmcp::model::{CallToolResult, Tool, ToolAnnotations};
use serde_json::{Value, json};

pub const CALENDAR_TOOL: &str = "juno_calendar";

const DESCRIPTION: &str = "The person's calendar, kept by Juno. action \"free\": from and to (ISO times with the person's offset, e.g. 2026-12-09T09:00:00+08:00), minutes (default 60), dayStart and dayEnd hours (default 9 and 18), weekends (default false); returns free slots to offer an employer. action \"hold\": title (e.g. \"Interview with Acme\"), kind (interview, deadline, followUp, other), start and end (ISO), place (address or \"Video call\"; never a passcode), jobKey if it's for a job, why. The person approves the hold on a card that shows any clash; call again with the same hold to keep waiting. Never accept an interview time on a page before the hold is approved. action \"list\": what's coming up (other people's plans show as Busy). action \"cancel\" with id: remove a hold you made.";

#[must_use]
pub fn definition() -> Tool {
    Tool::new(
        CALENDAR_TOOL,
        DESCRIPTION,
        schema(json!({
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": ["free", "hold", "list", "cancel"]},
                "from": {"type": "string"},
                "to": {"type": "string"},
                "minutes": {"type": "integer", "minimum": 15, "maximum": 480},
                "dayStart": {"type": "integer", "minimum": 0, "maximum": 23},
                "dayEnd": {"type": "integer", "minimum": 1, "maximum": 24},
                "weekends": {"type": "boolean"},
                "title": {"type": "string"},
                "kind": {"type": "string", "enum": ["interview", "deadline", "followUp", "other"]},
                "start": {"type": "string"},
                "end": {"type": "string"},
                "place": {"type": "string"},
                "jobKey": {"type": "string"},
                "why": {"type": "string"},
                "id": {"type": "string"}
            },
            "required": ["action"]
        })),
    )
    .with_annotations(
        ToolAnnotations::with_title("Calendar")
            .read_only(false)
            .destructive(false)
            .idempotent(false),
    )
}

fn time_arg(args: &Value, key: &str) -> Result<Option<DateTime<FixedOffset>>, String> {
    match str_arg(args, key) {
        None => Ok(None),
        Some(value) => DateTime::parse_from_rfc3339(&value).map(Some).map_err(|_| {
            format!("juno_calendar: \"{key}\" must be an ISO time like 2026-12-09T10:00:00+08:00.")
        }),
    }
}

fn hour_arg(args: &Value, key: &str, default: u32) -> u32 {
    args.get(key)
        .and_then(Value::as_u64)
        .and_then(|hour| u32::try_from(hour).ok())
        .filter(|hour| *hour <= 24)
        .unwrap_or(default)
}

pub async fn call(handsoff: &Handsoff, session: &str, agent: &str, args: &Value) -> CallToolResult {
    match str_arg(args, "action").as_deref() {
        Some("free") => free(handsoff, args).await,
        Some("hold") => hold(handsoff, session, agent, args).await,
        Some("list") => {
            let events: Vec<Value> = handsoff
                .calendar
                .upcoming(now_ms(), 30)
                .await
                .into_iter()
                .map(|event| {
                    let when = event.when();
                    if event.agent.as_deref() == Some(agent) {
                        json!({"id": event.id, "title": event.title, "kind": event.kind,
                               "when": when, "place": event.place, "job": event.job})
                    } else {
                        // Only the time: the person's own plans and other agents' holds stay private.
                        json!({"title": "Busy", "when": when})
                    }
                })
                .collect();
            text(
                json!({"events": events}),
                format!("{} coming up.", events.len()),
            )
        }
        Some("cancel") => {
            let Some(id) = str_arg(args, "id") else {
                return error("juno_calendar cancel: \"id\" is required.");
            };
            let Some(event) = handsoff.calendar.remove(&id, Some(agent)).await else {
                return error(format!("juno_calendar cancel: you have no hold {id}."));
            };
            handsoff
                .inbox
                .post_update(
                    format!("calendar-cancel:{}", event.id),
                    format!("{agent} removed a hold: {}", event.title),
                    Some(event.when()),
                    None,
                    event.errand.clone(),
                    agent,
                )
                .await;
            text(json!({"removed": id}), "Removed, and the person was told.")
        }
        _ => error("juno_calendar: action must be free, hold, list or cancel."),
    }
}

async fn free(handsoff: &Handsoff, args: &Value) -> CallToolResult {
    let (from, to) = match (time_arg(args, "from"), time_arg(args, "to")) {
        (Ok(Some(from)), Ok(Some(to))) => (from, to),
        (Err(message), _) | (_, Err(message)) => return error(message),
        _ => return error("juno_calendar free: \"from\" and \"to\" are required."),
    };
    if to - from > Duration::days(31) {
        return error("juno_calendar free: look at most 31 days ahead.");
    }
    let query = FreeQuery {
        from,
        to,
        minutes: args.get("minutes").and_then(Value::as_i64).unwrap_or(60),
        day_start_hour: hour_arg(args, "dayStart", 9),
        day_end_hour: hour_arg(args, "dayEnd", 18),
        weekends: args
            .get("weekends")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    };
    let slots: Vec<Value> = handsoff
        .calendar
        .free(&query)
        .await
        .into_iter()
        .map(|(start, end)| json!({"start": start.to_rfc3339(), "end": end.to_rfc3339()}))
        .collect();
    let message = if slots.is_empty() {
        "No free slots in that range; ask for a wider one.".to_string()
    } else {
        format!(
            "{} free slot(s). Offering times is fine; accepting one needs a hold first.",
            slots.len()
        )
    };
    text(json!({"slots": slots}), message)
}

async fn hold(handsoff: &Handsoff, session: &str, agent: &str, args: &Value) -> CallToolResult {
    let (start, end) = match (time_arg(args, "start"), time_arg(args, "end")) {
        (Ok(Some(start)), Ok(end)) => (start, end),
        (Err(message), _) | (_, Err(message)) => return error(message),
        _ => return error("juno_calendar hold: \"start\" is required."),
    };
    let kind = str_arg(args, "kind")
        .and_then(|kind| EventKind::parse(&kind))
        .filter(|kind| *kind != EventKind::Busy)
        .unwrap_or(EventKind::Other);
    // A deadline is a moment; anything else defaults to an hour.
    let end = end.unwrap_or_else(|| {
        start
            + if kind == EventKind::Deadline {
                Duration::minutes(1)
            } else {
                Duration::hours(1)
            }
    });
    let job = match str_arg(args, "jobKey") {
        Some(key) if handsoff.jobs.get(&key).await.is_none() => {
            return error(format!("juno_calendar hold: there's no job {key}."));
        }
        key => key,
    };
    let new = NewEvent {
        title: str_arg(args, "title").unwrap_or_default(),
        kind,
        start,
        end,
        place: str_arg(args, "place"),
        agent: Some(agent.to_string()),
        errand: handsoff.errand_for_session(session).await,
        job: job.clone(),
    };
    if let Err(reason) = super::calendar::check(&new) {
        return error(format!("juno_calendar hold: {reason}"));
    }
    let starts_ms = start.timestamp_millis();
    let ends_ms = end.timestamp_millis();
    let clashes = if kind == EventKind::Deadline {
        Vec::new()
    } else {
        handsoff.calendar.clashes(starts_ms, ends_ms).await
    };
    let when = super::calendar::describe_span(starts_ms, ends_ms, *start.offset());
    let mut values = vec![
        LabelledValue {
            label: kind.label().into(),
            value: new.title.trim().to_string(),
        },
        LabelledValue {
            label: "When".into(),
            value: when.clone(),
        },
    ];
    if let Some(place) = &new.place {
        values.push(LabelledValue {
            label: "Where".into(),
            value: place.clone(),
        });
    }
    if !clashes.is_empty() {
        values.push(LabelledValue {
            label: "Clashes with".into(),
            value: clashes
                .iter()
                .map(|event| format!("{} ({})", event.title, event.when()))
                .collect::<Vec<_>>()
                .join("\n"),
        });
    }
    if let Some(why) = str_arg(args, "why") {
        values.push(LabelledValue {
            label: "Why".into(),
            value: why,
        });
    }
    let item = open_and_wait(
        handsoff,
        OpenItem {
            kind: Some(ItemKind::Approve),
            fingerprint: format!(
                "calendar:{agent}:{}:{starts_ms}:{ends_ms}",
                new.title.trim()
            ),
            headline: format!("Put on your calendar: {}", new.title.trim()),
            detail: Some(if clashes.is_empty() {
                format!("{agent} wants to hold this time. You're free then.")
            } else {
                format!("{agent} wants to hold this time, but it clashes with something you have.")
            }),
            values,
            errand: new.errand.clone(),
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
            "The hold is with the person. Don't accept the time on the page yet; call again with the same hold to keep waiting.",
        ),
        ItemState::Declined => text(
            json!({"status": "declined"}),
            "The person declined this time. Ask juno_calendar free for other slots.",
        ),
        ItemState::Approved | ItemState::Done => {
            let event = match handsoff.calendar.add(new).await {
                Ok(event) => event,
                Err(reason) => return error(format!("Approved, but not saved: {reason}")),
            };
            if let Some(key) = &job {
                let note = format!("{}: {}", kind.label(), event.when());
                handsoff
                    .jobs
                    .update(key, |job| {
                        if kind == EventKind::Interview && job.stage == Stage::Submitted {
                            job.stage = Stage::Interview;
                        }
                        job.note(note);
                    })
                    .await;
            }
            let mut audit = AuditRecord::new(
                AuditEvent::CalendarHold,
                format!("{}: {}", event.title, event.when()),
                "person",
            );
            audit.agent = Some(agent.to_string());
            audit.session = Some(session.to_string());
            audit.item = Some(item.id.clone());
            handsoff.audit.record(&audit);
            text(
                json!({"status": "held", "eventId": event.id, "when": when}),
                "On the calendar. You may now accept this time on the page; Juno reminds the person beforehand.",
            )
        }
    }
}
