//! Juno's watch runner: checks due watches in background tabs (see `services::handsoff::watch`).
//!
//! Every minute the runtime calls [`run_due_watches`]. For each due watch (a few at a time) it
//! opens the page in a background tab, reads the page's text in BrowserOS's isolated world, closes
//! the tab, and hands the text to `Watches::checked`, which decides whether anything is new. No
//! model sees the text unless it becomes a hit, and a hit's excerpt has codes masked. A page that
//! turns out to be a bot check or a refusal is noted on the watch for the person, never solved.
//! The same tick posts calendar reminders.

use crate::{
    AppState,
    services::handsoff::{
        calendar::EventKind,
        checks::{detect, site_name},
        store::now_ms,
        watch::Hit,
    },
};
use browseros_core::{PageJs, pages::NewPageOptions};
use std::time::Duration;

/// Watches checked per minute, so watching never floods the browser with tabs.
const PER_TICK: usize = 3;

pub(crate) async fn run_due_watches(state: &AppState) {
    let handsoff = &state.handsoff;
    let now = now_ms();
    // Calendar reminders share this minute tick, so the runtime keeps a single Juno timer.
    remind_calendar(state, now).await;
    // Device sync rides the same tick: take the other computers' changes, write ours.
    let report = handsoff.sync_devices().await;
    for problem in &report.problems {
        tracing::debug!(%problem, "device sync");
    }
    let due = handsoff.watches.due(now, PER_TICK).await;
    if due.is_empty() {
        return;
    }
    for watch in due {
        let hit = match &watch.url {
            None => handsoff.watches.checked(&watch.id, None, now).await,
            Some(url) => match read_page(state, url).await {
                Ok(text) => handsoff.watches.checked(&watch.id, Some(&text), now).await,
                Err(problem) => {
                    handsoff.watches.failed(&watch.id, &problem, now).await;
                    None
                }
            },
        };
        if let Some(hit) = hit {
            tell_person(state, &hit, watch.site.as_deref(), watch.errand.clone()).await;
        }
    }
}

/// An Update before each calendar event: a day before a deadline, an hour before anything else.
async fn remind_calendar(state: &AppState, now: i64) {
    for event in state.handsoff.calendar.due_reminders(now).await {
        let soon = if event.kind == EventKind::Deadline {
            "Tomorrow"
        } else {
            "Soon"
        };
        let detail = match &event.place {
            Some(place) => format!("{} · {place}", event.when()),
            None => event.when(),
        };
        state
            .handsoff
            .inbox
            .post_update(
                format!("calendar-reminder:{}", event.id),
                format!("{soon}: {}", event.title),
                Some(detail),
                None,
                event.errand.clone(),
                event.agent.as_deref().unwrap_or("Juno"),
            )
            .await;
    }
}

async fn tell_person(state: &AppState, hit: &Hit, site: Option<&str>, errand: Option<String>) {
    let headline = match site {
        Some(site) => format!("{}: {}", site_name(site), hit.what),
        None => hit.what.clone(),
    };
    state
        .handsoff
        .inbox
        .post_update(
            format!("watch-hit:{}:{}", hit.watch, hit.at_ms),
            headline,
            Some(hit.excerpt.clone()),
            site.map(str::to_string),
            errand,
            &hit.agent,
        )
        .await;
}

/// Opens `url` in a background tab, reads its text and closes the tab.
async fn read_page(state: &AppState, url: &str) -> Result<String, String> {
    let browser = state
        .browser
        .session()
        .await
        .ok_or("The browser isn't running.")?;
    let view = browseros_core::BrowserView::capture_withholding(
        browser,
        None,
        None,
        false,
        state.withheld_features(),
    )
    .await;
    let opened = view
        .open_page(
            url,
            NewPageOptions {
                background: Some(true),
                ..NewPageOptions::default()
            },
        )
        .await
        .map_err(|error| format!("Couldn't open the page ({error})."))?;
    let page = opened.page.page_id.clone();
    let result = async {
        let status = match &opened.load {
            Some(Ok(outcome)) => outcome.status.map(u64::from),
            Some(Err(error)) => return Err(format!("The page didn't load ({error}).")),
            None => None,
        };
        let session = view
            .page_session(page.clone())
            .await
            .map_err(|error| format!("Couldn't read the page ({error})."))?;
        // Let client-side pages render their lists.
        tokio::time::sleep(Duration::from_secs(2)).await;
        let read: serde_json::Value = PageJs::isolated(&session.session)
            .timeout(Duration::from_secs(10))
            .eval("({ title: document.title, url: location.href, text: document.body ? document.body.innerText.slice(0, 300000) : '' })")
            .await
            .map_err(|error| format!("Couldn't read the page ({error})."))?;
        let title = read.get("title").and_then(serde_json::Value::as_str).unwrap_or_default();
        let at = read.get("url").and_then(serde_json::Value::as_str).unwrap_or(url);
        if detect(title, at, status).is_some() {
            return Err("A check or a refusal is in the way; Juno will try again later.".into());
        }
        Ok(read
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string())
    }
    .await;
    if let Err(error) = view.close_page(page).await {
        tracing::warn!(%error, "could not close a watch tab");
    }
    result
}
