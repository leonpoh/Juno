//! Calendar: interview holds, deadlines and follow-ups, kept on the person's computer.
//!
//! Agents propose a hold ("Interview with Acme, Tue 10:00"); the person approves it on a card that
//! shows any clash, and only then does it go on Juno's calendar. Each event can be added to the
//! person's own calendar app as an `.ics` file from Home, so nothing is synced to a cloud calendar.
//! The person can block out busy times; agents see those as "Busy" with no title, and can ask for
//! free slots without seeing anything else. Juno reminds the person before each event (a day
//! before a deadline, an hour before anything else) with an Update in the inbox.

use super::store::{JsonStore, now_ms};
use chrono::{DateTime, Datelike, Duration, FixedOffset, TimeZone, Timelike, Utc, Weekday};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

const CALENDAR_FILE: &str = "calendar.json";
const MAX_TITLE_CHARS: usize = 120;
const MAX_EVENT_MS: i64 = 12 * 60 * 60 * 1000;
const MAX_EVENTS: usize = 2_000;
const MAX_SLOTS: usize = 10;
const SLOT_STEP_MINUTES: i64 = 30;
const DEADLINE_LEAD_MS: i64 = 24 * 60 * 60 * 1000;
const EVENT_LEAD_MS: i64 = 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EventKind {
    Interview,
    Deadline,
    FollowUp,
    Busy,
    Other,
}

impl EventKind {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Interview => "Interview",
            Self::Deadline => "Deadline",
            Self::FollowUp => "Follow-up",
            Self::Busy => "Busy",
            Self::Other => "Event",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "interview" => Some(Self::Interview),
            "deadline" => Some(Self::Deadline),
            "followup" | "follow-up" | "follow_up" => Some(Self::FollowUp),
            "busy" => Some(Self::Busy),
            "other" | "event" => Some(Self::Other),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: String,
    pub title: String,
    pub kind: EventKind,
    pub starts_ms: i64,
    pub ends_ms: i64,
    /// The offset the time was given in, so the person sees the time they were told.
    #[serde(default)]
    pub offset_minutes: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// `None` when the person added it themselves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default)]
    pub reminded: bool,
    pub created_ms: i64,
}

impl Event {
    #[must_use]
    pub fn offset(&self) -> FixedOffset {
        FixedOffset::east_opt(self.offset_minutes * 60).unwrap_or_else(utc)
    }

    /// "Tue 9 Dec, 10:00–11:00 (+08:00)".
    #[must_use]
    pub fn when(&self) -> String {
        describe_span(self.starts_ms, self.ends_ms, self.offset())
    }
}

fn utc() -> FixedOffset {
    FixedOffset::east_opt(0).unwrap_or_else(|| unreachable!())
}

fn at(ms: i64, offset: FixedOffset) -> DateTime<FixedOffset> {
    offset.timestamp_millis_opt(ms).single().unwrap_or_else(|| {
        Utc.timestamp_millis_opt(0)
            .single()
            .unwrap_or_default()
            .fixed_offset()
    })
}

#[must_use]
pub fn describe_span(starts_ms: i64, ends_ms: i64, offset: FixedOffset) -> String {
    let start = at(starts_ms, offset);
    let end = at(ends_ms, offset);
    let day = start.format("%a %-d %b");
    // A deadline is a moment, shown as one time rather than a one-minute span.
    if ends_ms - starts_ms <= 60_000 {
        return format!("{day}, {} ({offset})", start.format("%H:%M"));
    }
    if start.date_naive() == end.date_naive() {
        format!(
            "{day}, {}–{} ({offset})",
            start.format("%H:%M"),
            end.format("%H:%M")
        )
    } else {
        format!(
            "{day} {} – {} ({offset})",
            start.format("%H:%M"),
            end.format("%a %-d %b %H:%M")
        )
    }
}

/// What an agent or the person asks to put on the calendar.
#[derive(Clone, Debug)]
pub struct NewEvent {
    pub title: String,
    pub kind: EventKind,
    pub start: DateTime<FixedOffset>,
    pub end: DateTime<FixedOffset>,
    pub place: Option<String>,
    pub agent: Option<String>,
    pub errand: Option<String>,
    pub job: Option<String>,
}

/// Checks a new event before it reaches a card or the calendar.
pub fn check(new: &NewEvent) -> Result<(), String> {
    let title = new.title.trim();
    if title.is_empty() {
        return Err("Give the event a title the person will recognise.".into());
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(format!(
            "Keep the title under {MAX_TITLE_CHARS} characters."
        ));
    }
    let length = new.end.timestamp_millis() - new.start.timestamp_millis();
    if length <= 0 {
        return Err("The end must be after the start.".into());
    }
    if length > MAX_EVENT_MS {
        return Err("Events are at most 12 hours long.".into());
    }
    let text = format!("{title} {}", new.place.as_deref().unwrap_or_default());
    if !super::mail::find_codes(&text).is_empty() {
        return Err("Events can't carry codes; meeting passcodes stay in the email.".into());
    }
    Ok(())
}

pub struct Calendar {
    store: JsonStore,
    events: Mutex<Vec<Event>>,
}

impl Calendar {
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let events = store
            .load::<Vec<Event>>(CALENDAR_FILE)
            .ok()
            .flatten()
            .unwrap_or_default();
        Self {
            store,
            events: Mutex::new(events),
        }
    }

    fn save(&self, events: &[Event]) {
        if let Err(error) = self.store.save(CALENDAR_FILE, &events) {
            tracing::warn!(%error, "could not save the calendar");
        }
    }

    /// Every event, soonest first.
    pub async fn list(&self) -> Vec<Event> {
        let mut events = self.events.lock().await.clone();
        events.sort_by_key(|event| event.starts_ms);
        events
    }

    pub async fn get(&self, id: &str) -> Option<Event> {
        self.events
            .lock()
            .await
            .iter()
            .find(|event| event.id == id)
            .cloned()
    }

    /// Events still to come (or under way), soonest first.
    pub async fn upcoming(&self, now: i64, limit: usize) -> Vec<Event> {
        let mut events: Vec<Event> = self
            .list()
            .await
            .into_iter()
            .filter(|event| event.ends_ms > now)
            .collect();
        events.truncate(limit);
        events
    }

    /// Events that overlap a span. Deadlines are moments, not busy time, so they never clash.
    pub async fn clashes(&self, starts_ms: i64, ends_ms: i64) -> Vec<Event> {
        self.list()
            .await
            .into_iter()
            .filter(|event| event.kind != EventKind::Deadline)
            .filter(|event| event.starts_ms < ends_ms && starts_ms < event.ends_ms)
            .collect()
    }

    pub async fn add(&self, new: NewEvent) -> Result<Event, String> {
        check(&new)?;
        let event = Event {
            id: format!("event-{}", ulid::Ulid::new()),
            title: new.title.trim().to_string(),
            kind: new.kind,
            starts_ms: new.start.timestamp_millis(),
            ends_ms: new.end.timestamp_millis(),
            offset_minutes: new.start.offset().local_minus_utc() / 60,
            place: new
                .place
                .map(|place| place.trim().to_string())
                .filter(|place| !place.is_empty()),
            agent: new.agent,
            errand: new.errand,
            job: new.job,
            reminded: false,
            created_ms: now_ms(),
        };
        let mut events = self.events.lock().await;
        events.push(event.clone());
        // Past events go first when the calendar is full.
        if events.len() > MAX_EVENTS {
            events.sort_by_key(|event| event.ends_ms);
            let overflow = events.len() - MAX_EVENTS;
            events.drain(..overflow);
        }
        self.save(&events);
        Ok(event)
    }

    /// Removes an event. An agent may remove only the holds it made; the person any.
    pub async fn remove(&self, id: &str, agent: Option<&str>) -> Option<Event> {
        let mut events = self.events.lock().await;
        let index = events.iter().position(|event| {
            event.id == id && agent.is_none_or(|agent| event.agent.as_deref() == Some(agent))
        })?;
        let removed = events.remove(index);
        self.save(&events);
        Some(removed)
    }

    /// Events whose reminder is due: a day before a deadline, an hour before anything else.
    /// Each is returned once.
    pub async fn due_reminders(&self, now: i64) -> Vec<Event> {
        let mut events = self.events.lock().await;
        let mut due = Vec::new();
        for event in events.iter_mut() {
            if event.reminded || event.kind == EventKind::Busy {
                continue;
            }
            let lead = if event.kind == EventKind::Deadline {
                DEADLINE_LEAD_MS
            } else {
                EVENT_LEAD_MS
            };
            if event.starts_ms - lead <= now {
                event.reminded = true;
                // Something added after its start has nothing left to remind about.
                if event.starts_ms > now {
                    due.push(event.clone());
                }
            }
        }
        if events.iter().any(|event| event.reminded) {
            self.save(&events);
        }
        due
    }

    /// Free slots of `minutes` between `from` and `to`, within working hours in `from`'s offset,
    /// weekdays only unless `weekends`. Busy time includes every event but deadlines.
    pub async fn free(
        &self,
        wanted: &FreeQuery,
    ) -> Vec<(DateTime<FixedOffset>, DateTime<FixedOffset>)> {
        let busy = self
            .clashes(wanted.from.timestamp_millis(), wanted.to.timestamp_millis())
            .await;
        free_slots(wanted, &busy)
    }
}

#[derive(Clone, Debug)]
pub struct FreeQuery {
    pub from: DateTime<FixedOffset>,
    pub to: DateTime<FixedOffset>,
    pub minutes: i64,
    pub day_start_hour: u32,
    pub day_end_hour: u32,
    pub weekends: bool,
}

fn free_slots(
    wanted: &FreeQuery,
    busy: &[Event],
) -> Vec<(DateTime<FixedOffset>, DateTime<FixedOffset>)> {
    let mut slots = Vec::new();
    if wanted.minutes <= 0 || wanted.to <= wanted.from {
        return slots;
    }
    let length = Duration::minutes(wanted.minutes);
    let step = Duration::minutes(SLOT_STEP_MINUTES);
    // Start on the first step boundary at or after `from`.
    let mut start = wanted.from;
    let past = i64::from(start.minute()) % SLOT_STEP_MINUTES;
    if past != 0 || start.second() != 0 {
        start += Duration::minutes(SLOT_STEP_MINUTES - past)
            - Duration::seconds(i64::from(start.second()));
    }
    while start + length <= wanted.to && slots.len() < MAX_SLOTS {
        let end = start + length;
        let weekday_ok = wanted.weekends || !matches!(start.weekday(), Weekday::Sat | Weekday::Sun);
        let in_hours = start.hour() >= wanted.day_start_hour
            && start.date_naive() == end.date_naive()
            && (end.hour() < wanted.day_end_hour
                || (end.hour() == wanted.day_end_hour && end.minute() == 0));
        let (s, e) = (start.timestamp_millis(), end.timestamp_millis());
        let clear = busy
            .iter()
            .all(|event| event.ends_ms <= s || e <= event.starts_ms);
        if weekday_ok && in_hours && clear {
            slots.push((start, end));
            // Offer distinct slots, not every half hour of the same morning.
            start = end;
        } else {
            start += step;
        }
    }
    slots
}

fn ics_escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\n', "\\n")
}

fn ics_time(ms: i64) -> String {
    at(ms, utc()).format("%Y%m%dT%H%M%SZ").to_string()
}

/// The event as an iCalendar file the person can open in their own calendar app.
#[must_use]
pub fn ics(event: &Event) -> String {
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//Juno//Hands-off browser//EN".to_string(),
        "BEGIN:VEVENT".to_string(),
        format!("UID:{}@juno.local", event.id),
        format!("DTSTAMP:{}", ics_time(event.created_ms)),
        format!("DTSTART:{}", ics_time(event.starts_ms)),
        format!("DTEND:{}", ics_time(event.ends_ms)),
        format!("SUMMARY:{}", ics_escape(&event.title)),
    ];
    if let Some(place) = &event.place {
        lines.push(format!("LOCATION:{}", ics_escape(place)));
    }
    if event.kind != EventKind::Busy {
        let lead = if event.kind == EventKind::Deadline {
            "-P1D"
        } else {
            "-PT1H"
        };
        lines.extend([
            "BEGIN:VALARM".to_string(),
            "ACTION:DISPLAY".to_string(),
            format!("DESCRIPTION:{}", ics_escape(&event.title)),
            format!("TRIGGER:{lead}"),
            "END:VALARM".to_string(),
        ]);
    }
    lines.extend(["END:VEVENT".to_string(), "END:VCALENDAR".to_string()]);
    let mut out = lines.join("\r\n");
    out.push_str("\r\n");
    out
}


/// Device sync (`sync.rs`): the whole document out, and a merged one back in.
impl Calendar {
    pub(super) async fn sync_export(&self) -> serde_json::Value {
        serde_json::to_value(&*self.events.lock().await).unwrap_or_default()
    }

    pub(super) async fn sync_import(&self, value: serde_json::Value) -> anyhow::Result<()> {
        let next: Vec<Event> = serde_json::from_value(value)?;
        let mut events = self.events.lock().await;
        self.save(&next);
        *events = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(value: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(value).unwrap_or_else(|_| unreachable!())
    }

    fn calendar() -> (tempfile::TempDir, Calendar) {
        let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let calendar = Calendar::open(JsonStore::at(dir.path().to_path_buf()));
        (dir, calendar)
    }

    fn new(title: &str, kind: EventKind, start: &str, end: &str) -> NewEvent {
        NewEvent {
            title: title.into(),
            kind,
            start: t(start),
            end: t(end),
            place: None,
            agent: Some("Claude".into()),
            errand: None,
            job: None,
        }
    }

    #[tokio::test]
    async fn holds_clash_but_deadlines_do_not() {
        let (_dir, calendar) = calendar();
        calendar
            .add(new(
                "Dentist",
                EventKind::Busy,
                "2026-12-09T10:00:00+08:00",
                "2026-12-09T11:00:00+08:00",
            ))
            .await
            .unwrap_or_else(|_| unreachable!());
        calendar
            .add(new(
                "Acme closes",
                EventKind::Deadline,
                "2026-12-09T10:30:00+08:00",
                "2026-12-09T10:31:00+08:00",
            ))
            .await
            .unwrap_or_else(|_| unreachable!());
        let clashes = calendar
            .clashes(
                t("2026-12-09T10:30:00+08:00").timestamp_millis(),
                t("2026-12-09T11:30:00+08:00").timestamp_millis(),
            )
            .await;
        assert_eq!(clashes.len(), 1);
        assert_eq!(clashes[0].title, "Dentist");
    }

    #[tokio::test]
    async fn free_slots_skip_busy_time_nights_and_weekends() {
        let (_dir, calendar) = calendar();
        calendar
            .add(new(
                "Busy",
                EventKind::Busy,
                "2026-12-11T09:00:00+08:00",
                "2026-12-11T12:00:00+08:00",
            ))
            .await
            .unwrap_or_else(|_| unreachable!());
        let slots = calendar
            .free(&FreeQuery {
                // Thursday evening to Monday noon.
                from: t("2026-12-10T17:10:00+08:00"),
                to: t("2026-12-14T12:00:00+08:00"),
                minutes: 60,
                day_start_hour: 9,
                day_end_hour: 18,
                weekends: false,
            })
            .await;
        let starts: Vec<String> = slots.iter().map(|(start, _)| start.to_rfc3339()).collect();
        // 17:30 + 1h runs past 18:00, Friday morning is busy, the weekend is skipped.
        assert_eq!(starts[0], "2026-12-11T12:00:00+08:00");
        assert!(
            starts
                .iter()
                .all(|start| !start.starts_with("2026-12-12") && !start.starts_with("2026-12-13"))
        );
        assert!(starts.contains(&"2026-12-14T09:00:00+08:00".to_string()));
    }

    #[tokio::test]
    async fn reminders_come_once_and_agents_remove_only_their_own() {
        let (_dir, calendar) = calendar();
        let interview = calendar
            .add(new(
                "Interview with Acme",
                EventKind::Interview,
                "2026-12-09T10:00:00+08:00",
                "2026-12-09T11:00:00+08:00",
            ))
            .await
            .unwrap_or_else(|_| unreachable!());
        let mut mine = new(
            "Busy",
            EventKind::Busy,
            "2026-12-09T13:00:00+08:00",
            "2026-12-09T14:00:00+08:00",
        );
        mine.agent = None;
        let busy = calendar.add(mine).await.unwrap_or_else(|_| unreachable!());

        let early = t("2026-12-09T08:30:00+08:00").timestamp_millis();
        assert!(calendar.due_reminders(early).await.is_empty());
        let near = t("2026-12-09T09:15:00+08:00").timestamp_millis();
        assert_eq!(calendar.due_reminders(near).await.len(), 1);
        assert!(calendar.due_reminders(near).await.is_empty());

        assert!(calendar.remove(&busy.id, Some("Claude")).await.is_none());
        assert!(
            calendar
                .remove(&interview.id, Some("Other agent"))
                .await
                .is_none()
        );
        assert!(
            calendar
                .remove(&interview.id, Some("Claude"))
                .await
                .is_some()
        );
        assert!(calendar.remove(&busy.id, None).await.is_some());
    }

    #[test]
    fn checks_titles_lengths_and_codes() {
        assert!(
            check(&new(
                "",
                EventKind::Other,
                "2026-12-09T10:00:00Z",
                "2026-12-09T11:00:00Z"
            ))
            .is_err()
        );
        assert!(
            check(&new(
                "Call",
                EventKind::Other,
                "2026-12-09T11:00:00Z",
                "2026-12-09T10:00:00Z"
            ))
            .is_err()
        );
        assert!(
            check(&new(
                "Call",
                EventKind::Other,
                "2026-12-09T00:00:00Z",
                "2026-12-09T13:00:00Z"
            ))
            .is_err()
        );
        assert!(
            check(&new(
                "Zoom code 482913",
                EventKind::Other,
                "2026-12-09T10:00:00Z",
                "2026-12-09T11:00:00Z"
            ))
            .is_err()
        );
        assert!(
            check(&new(
                "Call with Acme",
                EventKind::Other,
                "2026-12-09T10:00:00Z",
                "2026-12-09T11:00:00Z"
            ))
            .is_ok()
        );
    }

    #[test]
    fn ics_has_utc_times_an_alarm_and_escapes_text() {
        let event = Event {
            id: "event-1".into(),
            title: "Interview, Acme; round 1".into(),
            kind: EventKind::Interview,
            starts_ms: t("2026-12-09T10:00:00+08:00").timestamp_millis(),
            ends_ms: t("2026-12-09T11:00:00+08:00").timestamp_millis(),
            offset_minutes: 480,
            place: Some("Zoom".into()),
            agent: None,
            errand: None,
            job: None,
            reminded: false,
            created_ms: 0,
        };
        let file = ics(&event);
        assert!(file.contains("DTSTART:20261209T020000Z\r\n"));
        assert!(file.contains("SUMMARY:Interview\\, Acme\\; round 1"));
        assert!(file.contains("TRIGGER:-PT1H"));
        assert_eq!(event.when(), "Wed 9 Dec, 10:00–11:00 (+08:00)");
        let deadline = Event {
            kind: EventKind::Deadline,
            ends_ms: event.starts_ms + 60_000,
            ..event
        };
        assert_eq!(deadline.when(), "Wed 9 Dec, 10:00 (+08:00)");
    }
}
