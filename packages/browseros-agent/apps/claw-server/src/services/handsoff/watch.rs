//! Watching and scheduling: Juno checks pages (and clocks) for agents, so nobody polls.
//!
//! An agent asks Juno to watch a page ("tell me when Acme posts a product role") or to remind it
//! at a time ("every weekday at 9"). Juno does the checking itself, in a background tab with no
//! model involved, so it costs no tokens and runs while the agent is away. Only a real change
//! (the text it was told to look for appearing, or new lines on the page) becomes a hit: the
//! person gets one Update, and the agent picks the hit up with `juno_watch hits` or sees the count
//! in `juno_status`. Every watch is listed for the person, who can stop it.
//!
//! ```text
//!   juno_watch add ─► Watches (watches.json) ─► Update "Claude is watching …"
//!   runner (every minute, api glue) ─► due watches ─► background tab ─► page text ─► check()
//!        hit ─► Update for the person + hits queue for the agent ─► juno_watch hits
//! ```
//!
//! Reading is always allowed, so a watch needs no approval; anything the agent does about a hit
//! meets the gate as usual. Watches are capped per agent and can't run more often than every
//! 15 minutes, so a watch can't hammer a site.

use super::store::{JsonStore, now_ms, site_of};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use tokio::sync::Mutex;

const WATCHES_FILE: &str = "watches.json";
pub const MIN_EVERY_MINUTES: u32 = 15;
pub const DEFAULT_EVERY_MINUTES: u32 = 60;
pub const MAX_PER_AGENT: usize = 10;
/// Lines kept from the last look, to tell new lines from old ones.
const KEEP_LINES: usize = 2_000;
const MINUTE_MS: i64 = 60_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watch {
    pub id: String,
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<String>,
    /// What the person reads: "New product roles at Acme".
    pub what: String,
    /// The page to check; none for a plain reminder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    /// Text whose appearance counts as a hit; without it, any new line does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look_for: Option<String>,
    pub every_minutes: u32,
    pub next_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until_ms: Option<i64>,
    #[serde(default)]
    pub active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_checked_ms: Option<i64>,
    /// Why the last check didn't read the page ("A check is in the way"), shown to the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(default)]
    pub hits: u32,
    pub created_ms: i64,
    /// The computer that runs this watch, once device sync is on; the others only show it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(default)]
    seen_lines: Vec<String>,
    #[serde(default)]
    found_before: bool,
}

/// Something a watch found, waiting for its agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub watch: String,
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// New lines or the matching passage (codes masked), at most a few lines.
    pub excerpt: String,
    pub at_ms: i64,
    #[serde(skip)]
    pub agent: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    watches: Vec<Watch>,
    #[serde(default)]
    hits: Vec<(String, Hit)>,
}

pub struct Watches {
    store: JsonStore,
    state: Mutex<Saved>,
    /// This computer's sync id; set when device sync is on.
    me: std::sync::Mutex<Option<String>>,
}

/// What an agent asks to watch.
pub struct NewWatch {
    pub agent: String,
    pub errand: Option<String>,
    pub what: String,
    pub url: Option<String>,
    pub look_for: Option<String>,
    pub every_minutes: Option<u32>,
    pub first_at_ms: Option<i64>,
    pub until_ms: Option<i64>,
}

fn lines_of(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| line.chars().count() >= 3)
        .collect()
}

impl Watches {
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let saved = store
            .load::<Saved>(WATCHES_FILE)
            .ok()
            .flatten()
            .unwrap_or_default();
        Self {
            store,
            state: Mutex::new(saved),
            me: std::sync::Mutex::new(None),
        }
    }

    fn me(&self) -> Option<String> {
        self.me.lock().ok().and_then(|me| me.clone())
    }

    pub fn set_me(&self, device: Option<String>) {
        if let Ok(mut me) = self.me.lock() {
            *me = device;
        }
    }

    /// Device sync is on: new watches run here, and watches from other computers are left to
    /// them. Unowned watches made before sync was on are claimed by this computer.
    pub async fn set_device(&self, device: Option<String>) {
        self.set_me(device.clone());
        let Some(device) = device else { return };
        let mut state = self.state.lock().await;
        let mut changed = false;
        for watch in &mut state.watches {
            if watch.device.is_none() {
                watch.device = Some(device.clone());
                changed = true;
            }
        }
        if changed {
            self.save(&state);
        }
    }

    fn save(&self, saved: &Saved) {
        if let Err(error) = self.store.save(WATCHES_FILE, saved) {
            tracing::warn!(%error, "could not save watches");
        }
    }

    pub async fn list(&self) -> Vec<Watch> {
        self.state.lock().await.watches.clone()
    }

    pub async fn add(&self, new: NewWatch, now: i64) -> Result<Watch, String> {
        if new.what.trim().is_empty() {
            return Err("Say what to watch for, in plain words.".into());
        }
        let site = match &new.url {
            Some(url) => {
                let site = site_of(url).ok_or("That isn't a web address.")?;
                if super::settings::protected_page(url) {
                    return Err("Juno's and the browser's own pages can't be watched.".into());
                }
                Some(site)
            }
            None => None,
        };
        let every = new
            .every_minutes
            .unwrap_or(DEFAULT_EVERY_MINUTES)
            .max(MIN_EVERY_MINUTES);
        let mut state = self.state.lock().await;
        let mine = state
            .watches
            .iter()
            .filter(|watch| watch.active && watch.agent == new.agent)
            .count();
        if mine >= MAX_PER_AGENT {
            return Err(format!(
                "{} already has {MAX_PER_AGENT} watches; stop one first (juno_watch stop).",
                new.agent
            ));
        }
        let watch = Watch {
            id: format!("watch-{}", ulid::Ulid::new()),
            agent: new.agent,
            errand: new.errand,
            what: new.what.trim().to_string(),
            url: new.url,
            site,
            look_for: new.look_for.filter(|text| !text.trim().is_empty()),
            every_minutes: every,
            next_ms: new.first_at_ms.unwrap_or(now).max(now),
            until_ms: new.until_ms,
            active: true,
            last_checked_ms: None,
            problem: None,
            hits: 0,
            created_ms: now,
            seen_lines: Vec::new(),
            found_before: false,
            device: self.me(),
        };
        state.watches.push(watch.clone());
        self.save(&state);
        Ok(watch)
    }

    /// Stops or restarts a watch. Agents may only change their own; the person any.
    pub async fn set_active(&self, id: &str, active: bool, agent: Option<&str>) -> Option<Watch> {
        let mut state = self.state.lock().await;
        let watch = state
            .watches
            .iter_mut()
            .find(|watch| watch.id == id && agent.is_none_or(|agent| watch.agent == agent))?;
        watch.active = active;
        if active {
            watch.next_ms = now_ms();
        }
        let watch = watch.clone();
        self.save(&state);
        Some(watch)
    }

    /// Watches whose time has come, oldest due first. Ones past their end date stop.
    pub async fn due(&self, now: i64, limit: usize) -> Vec<Watch> {
        let mut state = self.state.lock().await;
        let mut changed = false;
        for watch in &mut state.watches {
            if watch.active && watch.until_ms.is_some_and(|until| until <= now) {
                watch.active = false;
                changed = true;
            }
        }
        if changed {
            self.save(&state);
        }
        let me = self.me();
        let mut due: Vec<Watch> = state
            .watches
            .iter()
            .filter(|watch| watch.active && watch.next_ms <= now)
            .filter(|watch| watch.device.is_none() || watch.device == me)
            .cloned()
            .collect();
        due.sort_by_key(|watch| watch.next_ms);
        due.truncate(limit);
        due
    }

    /// Records one look at a watch's page (or, for a reminder, that its time came). Returns the
    /// hit, if this look found something new.
    pub async fn checked(&self, id: &str, text: Option<&str>, now: i64) -> Option<Hit> {
        let mut state = self.state.lock().await;
        let watch = state.watches.iter_mut().find(|watch| watch.id == id)?;
        watch.last_checked_ms = Some(now);
        watch.problem = None;
        watch.next_ms = now + i64::from(watch.every_minutes) * MINUTE_MS;
        let excerpt = match (text, &watch.look_for) {
            // A reminder: its time is the news.
            (None, _) => Some(format!("It's time: {}", watch.what)),
            (Some(text), Some(look_for)) => {
                let needle = look_for.to_lowercase();
                let found = lines_of(text)
                    .into_iter()
                    .filter(|line| line.to_lowercase().contains(&needle))
                    .take(3)
                    .collect::<Vec<_>>();
                let was = watch.found_before;
                watch.found_before = !found.is_empty();
                (!was && !found.is_empty()).then(|| found.join("\n"))
            }
            (Some(text), None) => {
                let lines = lines_of(text);
                let seen: BTreeSet<&str> = watch.seen_lines.iter().map(String::as_str).collect();
                let first_look = watch.seen_lines.is_empty();
                let new: Vec<String> = lines
                    .iter()
                    .filter(|line| line.chars().count() >= 12 && !seen.contains(line.as_str()))
                    .take(3)
                    .cloned()
                    .collect();
                // Keep the union, so a line that comes and goes (a rotating banner) isn't news
                // every other look.
                let mut keep: Vec<String> = watch.seen_lines.clone();
                for line in lines {
                    if !seen.contains(line.as_str()) {
                        keep.push(line);
                    }
                }
                let overflow = keep.len().saturating_sub(KEEP_LINES);
                keep.drain(..overflow);
                watch.seen_lines = keep;
                (!first_look && !new.is_empty()).then(|| new.join("\n"))
            }
        };
        let hit = excerpt.map(|excerpt| Hit {
            watch: watch.id.clone(),
            what: watch.what.clone(),
            url: watch.url.clone(),
            excerpt: super::mail::mask(&excerpt).0,
            at_ms: now,
            agent: watch.agent.clone(),
        });
        if let Some(hit) = &hit {
            watch.hits += 1;
            let agent = watch.agent.clone();
            state.hits.push((agent, hit.clone()));
        }
        self.save(&state);
        hit
    }

    /// A look that couldn't read the page; tried again at the next interval.
    pub async fn failed(&self, id: &str, problem: &str, now: i64) {
        let mut state = self.state.lock().await;
        if let Some(watch) = state.watches.iter_mut().find(|watch| watch.id == id) {
            watch.last_checked_ms = Some(now);
            watch.problem = Some(problem.to_string());
            watch.next_ms = now + i64::from(watch.every_minutes) * MINUTE_MS;
        }
        self.save(&state);
    }

    /// Hits waiting for an agent (and its sub-agents), handed over once.
    pub async fn take_hits(&self, agent: &str) -> Vec<Hit> {
        let mut state = self.state.lock().await;
        let lower = agent.to_lowercase();
        let (mine, rest): (Vec<_>, Vec<_>) =
            std::mem::take(&mut state.hits)
                .into_iter()
                .partition(|(owner, _)| {
                    let owner = owner.to_lowercase();
                    owner == lower || owner.starts_with(&format!("{lower}/"))
                });
        state.hits = rest;
        if !mine.is_empty() {
            self.save(&state);
        }
        mine.into_iter().map(|(_, hit)| hit).collect()
    }

    pub async fn waiting_hits(&self, agent: &str) -> usize {
        let lower = agent.to_lowercase();
        self.state
            .lock()
            .await
            .hits
            .iter()
            .filter(|(owner, _)| owner.to_lowercase() == lower)
            .count()
    }
}


/// Device sync (`sync.rs`): the whole document out, and a merged one back in.
impl Watches {
    /// Only the watches travel; hits wait for an agent on the computer that found them.
    pub(super) async fn sync_export(&self) -> serde_json::Value {
        serde_json::to_value(&self.state.lock().await.watches).unwrap_or_default()
    }

    pub(super) async fn sync_import(&self, value: serde_json::Value) -> anyhow::Result<()> {
        let watches: Vec<Watch> = serde_json::from_value(value)?;
        let mut state = self.state.lock().await;
        state.watches = watches;
        self.save(&state);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watches() -> (tempfile::TempDir, Watches) {
        let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let watches = Watches::open(JsonStore::at(dir.path().to_path_buf()));
        (dir, watches)
    }

    fn new(url: Option<&str>, look_for: Option<&str>) -> NewWatch {
        NewWatch {
            agent: "Claude".into(),
            errand: None,
            what: "New product roles at Acme".into(),
            url: url.map(str::to_string),
            look_for: look_for.map(str::to_string),
            every_minutes: Some(5),
            first_at_ms: None,
            until_ms: None,
        }
    }

    #[tokio::test]
    async fn new_lines_are_news_but_the_first_look_and_old_lines_are_not() {
        let (_dir, watches) = watches();
        let watch = watches
            .add(new(Some("https://careers.acme.com/jobs"), None), 0)
            .await
            .unwrap_or_else(|reason| panic!("{reason}"));
        assert_eq!(watch.every_minutes, MIN_EVERY_MINUTES);
        let page = "Open roles\nSoftware Engineer, Payments\nDesigner, Growth team";
        assert!(watches.checked(&watch.id, Some(page), 0).await.is_none());
        assert!(watches.checked(&watch.id, Some(page), 1).await.is_none());
        let more = format!("{page}\nProduct Manager, Payments");
        let hit = watches
            .checked(&watch.id, Some(&more), 2)
            .await
            .unwrap_or_else(|| panic!("a new role is news"));
        assert_eq!(hit.excerpt, "Product Manager, Payments");
        // Back to the old page and then the role again: not news twice.
        assert!(watches.checked(&watch.id, Some(page), 3).await.is_none());
        assert!(watches.checked(&watch.id, Some(&more), 4).await.is_none());
        assert_eq!(watches.take_hits("claude").await.len(), 1);
        assert!(watches.take_hits("Claude").await.is_empty());
    }

    #[tokio::test]
    async fn looked_for_text_is_news_when_it_appears() {
        let (_dir, watches) = watches();
        let watch = watches
            .add(new(Some("https://shop.example/lamp"), Some("in stock")), 0)
            .await
            .unwrap_or_else(|reason| panic!("{reason}"));
        assert!(
            watches
                .checked(&watch.id, Some("Desk lamp\nSold out"), 0)
                .await
                .is_none()
        );
        let hit = watches
            .checked(&watch.id, Some("Desk lamp\nIn stock: ships today"), 1)
            .await
            .unwrap_or_else(|| panic!("back in stock is news"));
        assert_eq!(hit.excerpt, "In stock: ships today");
        assert!(
            watches
                .checked(&watch.id, Some("Desk lamp\nIn stock"), 2)
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn watches_are_due_on_time_capped_and_end() {
        let (_dir, watches) = watches();
        let reminder = watches
            .add(
                NewWatch {
                    first_at_ms: Some(10 * MINUTE_MS),
                    until_ms: Some(100 * MINUTE_MS),
                    ..new(None, None)
                },
                0,
            )
            .await
            .unwrap_or_else(|reason| panic!("{reason}"));
        assert!(watches.due(0, 5).await.is_empty());
        assert_eq!(watches.due(10 * MINUTE_MS, 5).await.len(), 1);
        let hit = watches.checked(&reminder.id, None, 10 * MINUTE_MS).await;
        assert!(hit.is_some_and(|hit| hit.excerpt.starts_with("It's time")));
        assert!(watches.due(11 * MINUTE_MS, 5).await.is_empty());
        assert_eq!(watches.due(25 * MINUTE_MS, 5).await.len(), 1);
        assert!(watches.due(100 * MINUTE_MS, 5).await.is_empty());
        for _ in 0..MAX_PER_AGENT {
            watches
                .add(new(Some("https://a.example"), None), 0)
                .await
                .unwrap_or_else(|reason| panic!("{reason}"));
        }
        assert!(
            watches
                .add(new(Some("https://a.example"), None), 0)
                .await
                .is_err()
        );
        assert!(
            watches
                .add(new(Some("chrome://settings"), None), 0)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn codes_in_what_a_watch_found_are_hidden() {
        let (_dir, watches) = watches();
        let watch = watches
            .add(new(Some("https://mail.example/inbox"), Some("acme")), 0)
            .await
            .unwrap_or_else(|reason| panic!("{reason}"));
        let hit = watches
            .checked(&watch.id, Some("Acme: your verification code is 482913"), 0)
            .await
            .unwrap_or_else(|| panic!("hit"));
        assert!(!hit.excerpt.contains("482913"));
    }
}
