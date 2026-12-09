//! Mission control's model: errands, the agents working on them, budgets, and the shared ledger
//! that stops two agents doing the same job.
//!
//! Agents report structured status through the `juno_status` tool (goal, current step in plain
//! words, progress, blocker, next ask) instead of free text, so the cockpit can render every agent
//! in one line and a person can read any agent's state in under five seconds. Errands persist in
//! `handsoff/errands.json`, so a long errand survives a restart and resumes where it left off.
//!
//! Status words follow the Allow-inbox spec: Working, Needs you, Parked, Done, Stopped. There is
//! no "Failed": a step that cannot be done is Stopped with a reason and a next step.

use super::{
    allow::{AllowItem, ItemState, LabelledValue},
    store::{JsonStore, now_ms},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tokio::sync::Mutex;

const ERRANDS_FILE: &str = "errands.json";
const LEDGER_FILE: &str = "ledger.json";
/// After this long without a status report or decision, a waiting errand shows as Parked.
pub const PARK_AFTER_MS: i64 = 30 * 60 * 1000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    NeedsYou,
    Working,
    Parked,
    Stopped,
    Done,
}

impl Status {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Working => "Working",
            Self::Parked => "Parked",
            Self::Stopped => "Stopped",
            Self::Done => "Done",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: u32,
    pub total: u32,
}

/// A blocker an agent reports as data; the browser turns it into an Allow item.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Blocker {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what_is_waiting: Option<String>,
}

/// One agent (or sub-agent) on an errand, as it last described itself.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatus {
    pub session: String,
    pub agent: String,
    /// The agent's own part of the errand ("Apply to Grab").
    pub goal: String,
    /// Intent, not clicks: "Filling in Grab's Workday application, page 3 of 6".
    pub step: String,
    /// Why, in one line: shown beside each action it takes until the next report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default)]
    pub progress: Option<Progress>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocker: Option<Blocker>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_ask: Option<String>,
    #[serde(default)]
    pub sites: Vec<String>,
    pub updated_ms: i64,
    /// Plain-words timeline of steps, newest last, capped.
    #[serde(default)]
    pub timeline: Vec<TimelineStep>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineStep {
    pub at_ms: i64,
    pub step: String,
}

/// Limits that stop a stuck agent looping.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Budget {
    pub max_actions: u32,
    pub max_minutes: u32,
    /// Cap on asks per errand per day; above it, items still open but do not notify.
    pub max_asks_per_day: u32,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            max_actions: 600,
            max_minutes: 240,
            max_asks_per_day: 20,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Errand {
    pub id: String,
    pub goal: String,
    pub created_ms: i64,
    pub updated_ms: i64,
    pub agents: Vec<AgentStatus>,
    pub budget: Budget,
    pub actions_used: u32,
    /// Set by the person (pause, stop) or by the errand finishing.
    #[serde(default)]
    pub paused: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_summary: Option<String>,
    /// Proof: confirmation numbers, links, what was sent.
    #[serde(default)]
    pub proof: Vec<LabelledValue>,
    /// Plain-words redirect from the person, handed to the agents with their next status report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redirect: Option<String>,
}

impl Errand {
    #[must_use]
    pub fn minutes_used(&self, now: i64) -> u32 {
        u32::try_from((now - self.created_ms).max(0) / 60_000).unwrap_or(u32::MAX)
    }

    /// Why the budget stops this errand, if it does.
    #[must_use]
    pub fn over_budget(&self, now: i64) -> Option<String> {
        if self.actions_used >= self.budget.max_actions {
            return Some(format!(
                "it used its budget of {} page actions",
                self.budget.max_actions
            ));
        }
        if self.minutes_used(now) >= self.budget.max_minutes {
            return Some(format!(
                "it used its time budget of {} minutes",
                self.budget.max_minutes
            ));
        }
        None
    }
}

/// Mission control's card for one errand: everything needed to read it in five seconds.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrandCard {
    #[serde(flatten)]
    pub errand: Errand,
    pub status: Status,
    pub status_label: String,
    /// One line of plain words: what it is doing, or what it needs.
    pub line: String,
    pub needs_you: usize,
    pub minutes_used: u32,
}

/// A claim in the shared ledger.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Claim {
    pub key: String,
    pub label: String,
    pub errand: Option<String>,
    pub session: String,
    pub agent: String,
    pub claimed_ms: i64,
}

#[derive(Default, Serialize, Deserialize)]
struct State {
    errands: BTreeMap<String, Errand>,
}

pub struct Mission {
    store: JsonStore,
    state: Mutex<State>,
    ledger: Mutex<BTreeMap<String, Claim>>,
}

/// Normalises a ledger key so "Acme — Software Engineer" found on two sites is one job.
#[must_use]
pub fn normalise_key(key: &str) -> String {
    key.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

impl Mission {
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let state = store
            .load::<State>(ERRANDS_FILE)
            .ok()
            .flatten()
            .unwrap_or_default();
        let ledger = store
            .load::<BTreeMap<String, Claim>>(LEDGER_FILE)
            .ok()
            .flatten()
            .unwrap_or_default();
        Self {
            store,
            state: Mutex::new(state),
            ledger: Mutex::new(ledger),
        }
    }

    fn save(&self, state: &State) {
        if let Err(error) = self.store.save(ERRANDS_FILE, state) {
            tracing::warn!(%error, "could not save errands");
        }
    }

    /// Records a status report, creating the errand on first report. Returns the errand.
    pub async fn report(
        &self,
        errand_id: Option<&str>,
        errand_goal: Option<&str>,
        status: AgentStatus,
    ) -> Errand {
        let mut state = self.state.lock().await;
        let now = now_ms();
        let id = errand_id
            .filter(|id| state.errands.contains_key(*id))
            .map(str::to_string)
            .or_else(|| {
                // An agent already on an errand keeps it without naming it.
                state
                    .errands
                    .values()
                    .find(|errand| {
                        errand
                            .agents
                            .iter()
                            .any(|agent| agent.session == status.session)
                            && errand.done_summary.is_none()
                    })
                    .map(|errand| errand.id.clone())
            })
            .unwrap_or_else(|| format!("errand-{}", ulid::Ulid::new()));
        let errand = state.errands.entry(id.clone()).or_insert_with(|| Errand {
            id: id.clone(),
            goal: errand_goal.unwrap_or(&status.goal).to_string(),
            created_ms: now,
            updated_ms: now,
            agents: Vec::new(),
            budget: Budget::default(),
            actions_used: 0,
            paused: false,
            stopped_reason: None,
            done_summary: None,
            proof: Vec::new(),
            redirect: None,
        });
        errand.updated_ms = now;
        match errand
            .agents
            .iter_mut()
            .find(|agent| agent.session == status.session)
        {
            Some(existing) => {
                let mut timeline = std::mem::take(&mut existing.timeline);
                if timeline.last().is_none_or(|last| last.step != status.step) {
                    timeline.push(TimelineStep {
                        at_ms: now,
                        step: status.step.clone(),
                    });
                }
                let start = timeline.len().saturating_sub(50);
                let mut sites = std::mem::take(&mut existing.sites);
                for site in &status.sites {
                    if !sites.contains(site) {
                        sites.push(site.clone());
                    }
                }
                *existing = AgentStatus {
                    timeline: timeline[start..].to_vec(),
                    sites,
                    ..status
                };
            }
            None => {
                let mut status = status;
                status.timeline = vec![TimelineStep {
                    at_ms: now,
                    step: status.step.clone(),
                }];
                errand.agents.push(status);
            }
        }
        let errand = errand.clone();
        self.save(&state);
        errand
    }

    /// The step and reason this session reported last, for the activity log.
    pub async fn current_step(&self, session: &str) -> Option<(String, Option<String>)> {
        let errand = self.errand_of_session(session).await?;
        errand
            .agents
            .into_iter()
            .find(|agent| agent.session == session)
            .map(|agent| (agent.step, agent.why))
    }

    pub async fn errand_of_session(&self, session: &str) -> Option<Errand> {
        self.state
            .lock()
            .await
            .errands
            .values()
            .find(|errand| {
                errand.done_summary.is_none()
                    && errand.agents.iter().any(|agent| agent.session == session)
            })
            .cloned()
    }

    pub async fn get(&self, id: &str) -> Option<Errand> {
        self.state.lock().await.errands.get(id).cloned()
    }

    /// Applies a change to one errand and saves.
    pub async fn update(&self, id: &str, change: impl FnOnce(&mut Errand)) -> Option<Errand> {
        let mut state = self.state.lock().await;
        let errand = state.errands.get_mut(id)?;
        change(errand);
        errand.updated_ms = now_ms();
        let errand = errand.clone();
        self.save(&state);
        Some(errand)
    }

    /// Removes an errand that has ended (stopped or done), so it leaves Home. A running or
    /// paused errand stays: stop it first. Returns whether it was removed.
    pub async fn remove(&self, id: &str) -> bool {
        let mut state = self.state.lock().await;
        let ended = state
            .errands
            .get(id)
            .is_some_and(|e| e.stopped_reason.is_some() || e.done_summary.is_some());
        if ended {
            state.errands.remove(id);
            self.save(&state);
        }
        ended
    }

    /// Stops every errand at once: the one button that stops them all.
    pub async fn stop_all(&self, reason: &str) -> usize {
        let mut state = self.state.lock().await;
        let mut stopped = 0;
        for errand in state.errands.values_mut() {
            if errand.done_summary.is_none() && errand.stopped_reason.is_none() {
                errand.stopped_reason = Some(reason.to_string());
                stopped += 1;
            }
        }
        self.save(&state);
        stopped
    }

    /// Counts one page action against the session's errand. Returns why it must stop, if it must:
    /// paused, stopped by the person, or over budget.
    pub async fn spend_action(&self, session: &str) -> Option<String> {
        let mut state = self.state.lock().await;
        let now = now_ms();
        let errand = state.errands.values_mut().find(|errand| {
            errand.done_summary.is_none()
                && errand.agents.iter().any(|agent| agent.session == session)
        })?;
        if let Some(reason) = &errand.stopped_reason {
            return Some(format!("The person stopped this errand ({reason})."));
        }
        if errand.paused {
            return Some("The person paused this errand.".to_string());
        }
        if let Some(reason) = errand.over_budget(now) {
            errand.stopped_reason = Some(format!("Stopped because {reason}"));
            let message = format!(
                "This errand stopped because {reason}. Report what you have done with juno_status and stop; the person can raise the budget and continue."
            );
            self.save(&state);
            return Some(message);
        }
        errand.actions_used += 1;
        // Saved lazily: action counts are cheap to lose, and saving on every click would churn.
        if errand.actions_used % 20 == 0 {
            self.save(&state);
        }
        None
    }

    /// Cards for mission control, sorted by what needs the person: needs you, working, parked,
    /// stopped, done.
    pub async fn cards(&self, items: &[AllowItem]) -> Vec<ErrandCard> {
        let state = self.state.lock().await;
        let now = now_ms();
        let mut cards: Vec<ErrandCard> = state
            .errands
            .values()
            .map(|errand| card(errand, items, now))
            .collect();
        cards.sort_by_key(|card| (card.status, -card.errand.updated_ms));
        cards
    }

    /// Claims a job in the shared ledger. `Err` names who already has it.
    pub async fn claim(&self, claim: Claim) -> Result<Claim, Claim> {
        let key = normalise_key(&claim.key);
        let mut ledger = self.ledger.lock().await;
        if let Some(existing) = ledger.get(&key)
            && existing.session != claim.session
        {
            return Err(existing.clone());
        }
        let claim = Claim {
            key: key.clone(),
            ..claim
        };
        ledger.insert(key, claim.clone());
        if let Err(error) = self.store.save(LEDGER_FILE, &*ledger) {
            tracing::warn!(%error, "could not save the ledger");
        }
        Ok(claim)
    }

    pub async fn claims(&self) -> Vec<Claim> {
        self.ledger.lock().await.values().cloned().collect()
    }

    /// Errands an agent left unfinished: not done and not stopped, with the agent (or one of its
    /// sub-agents) on them. Newest first.
    pub async fn unfinished_for(&self, agent: &str) -> Vec<Errand> {
        let lower = agent.to_lowercase();
        let mut errands: Vec<Errand> = self
            .state
            .lock()
            .await
            .errands
            .values()
            .filter(|errand| errand.done_summary.is_none() && errand.stopped_reason.is_none())
            .filter(|errand| {
                errand.agents.iter().any(|status| {
                    let name = status.agent.to_lowercase();
                    name == lower || name.starts_with(&format!("{lower}/"))
                })
            })
            .cloned()
            .collect();
        errands.sort_by_key(|errand| std::cmp::Reverse(errand.updated_ms));
        errands
    }

    /// Picks an errand back up in a new agent session (after a restart, or a new conversation):
    /// the agent's place on the errand and its claimed jobs move to `session`, so it keeps its
    /// own claims instead of being told another session holds them. Returns the old sessions.
    pub async fn resume(&self, errand_id: &str, agent: &str, session: &str) -> Option<Vec<String>> {
        let lower = agent.to_lowercase();
        let old: Vec<String>;
        {
            let mut state = self.state.lock().await;
            let errand = state.errands.get_mut(errand_id)?;
            if errand.done_summary.is_some() || errand.stopped_reason.is_some() {
                return None;
            }
            let mut mine: Vec<AgentStatus> = Vec::new();
            errand.agents.retain(|status| {
                if status.agent.to_lowercase() == lower && status.session != session {
                    mine.push(status.clone());
                    false
                } else {
                    true
                }
            });
            // Keep the latest place as this session's, with its timeline.
            mine.sort_by_key(|status| status.updated_ms);
            old = mine.iter().map(|status| status.session.clone()).collect();
            if let Some(mut latest) = mine.pop()
                && !errand.agents.iter().any(|status| status.session == session)
            {
                latest.session = session.to_string();
                latest.updated_ms = now_ms();
                errand.agents.push(latest);
            }
            errand.updated_ms = now_ms();
            self.save(&state);
        }
        let mut ledger = self.ledger.lock().await;
        let mut moved = false;
        for claim in ledger.values_mut() {
            if old.contains(&claim.session) {
                claim.session = session.to_string();
                moved = true;
            }
        }
        if moved && let Err(error) = self.store.save(LEDGER_FILE, &*ledger) {
            tracing::warn!(%error, "could not save the ledger");
        }
        Some(old)
    }
}

fn card(errand: &Errand, items: &[AllowItem], now: i64) -> ErrandCard {
    let sessions: Vec<&str> = errand
        .agents
        .iter()
        .map(|agent| agent.session.as_str())
        .collect();
    let waiting: Vec<&AllowItem> = items
        .iter()
        .filter(|item| {
            matches!(item.state, ItemState::Pending | ItemState::Later)
                && (item.errand.as_deref() == Some(errand.id.as_str())
                    || item
                        .sessions
                        .iter()
                        .any(|session| sessions.contains(&session.as_str())))
        })
        .collect();
    let latest = errand.agents.iter().max_by_key(|agent| agent.updated_ms);
    let (status, line) = if let Some(summary) = &errand.done_summary {
        (Status::Done, summary.clone())
    } else if let Some(reason) = &errand.stopped_reason {
        (
            Status::Stopped,
            format!("{reason}. Continue from the errand when ready."),
        )
    } else if errand.paused {
        (
            Status::Stopped,
            "Paused by you. Resume when ready.".to_string(),
        )
    } else if let Some(first) = waiting.first() {
        let quiet = now - errand.updated_ms > PARK_AFTER_MS;
        let line = if waiting.len() == 1 {
            first.headline.clone()
        } else {
            format!("{} (and {} more)", first.headline, waiting.len() - 1)
        };
        (
            if quiet {
                Status::Parked
            } else {
                Status::NeedsYou
            },
            line,
        )
    } else if now - errand.updated_ms > PARK_AFTER_MS {
        (
            Status::Parked,
            latest.map_or_else(
                || "Waiting".to_string(),
                |agent| format!("Last: {}", agent.step),
            ),
        )
    } else {
        (
            Status::Working,
            latest.map_or_else(|| "Starting".to_string(), |agent| agent.step.clone()),
        )
    };
    ErrandCard {
        errand: errand.clone(),
        status,
        status_label: status.label().to_string(),
        line,
        needs_you: waiting.len(),
        minutes_used: errand.minutes_used(now),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(session: &str, step: &str) -> AgentStatus {
        AgentStatus {
            session: session.into(),
            agent: "Claude".into(),
            goal: "Apply to 10 jobs".into(),
            step: step.into(),
            why: None,
            progress: Some(Progress { done: 1, total: 10 }),
            blocker: None,
            next_ask: None,
            sites: vec!["greenhouse.io".into()],
            updated_ms: now_ms(),
            timeline: Vec::new(),
        }
    }

    #[tokio::test]
    async fn reports_build_a_timeline_and_survive_restarts() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let store = JsonStore::at(dir.path().to_path_buf());
        let mission = Mission::open(store.clone());
        let errand = mission
            .report(None, Some("Job hunt"), status("s1", "Searching"))
            .await;
        mission
            .report(
                None,
                None,
                status("s1", "Filling in Acme's form, page 1 of 3"),
            )
            .await;
        let reopened = Mission::open(store);
        let again = reopened
            .get(&errand.id)
            .await
            .ok_or_else(|| anyhow::anyhow!("lost"))?;
        assert_eq!(again.goal, "Job hunt");
        assert_eq!(again.agents[0].timeline.len(), 2);
        let cards = reopened.cards(&[]).await;
        assert_eq!(cards[0].status, Status::Working);
        assert_eq!(cards[0].line, "Filling in Acme's form, page 1 of 3");
        Ok(())
    }

    #[tokio::test]
    async fn the_ledger_stops_two_agents_taking_the_same_job() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mission = Mission::open(JsonStore::at(dir.path().to_path_buf()));
        let claim = |session: &str, key: &str| Claim {
            key: key.into(),
            label: key.into(),
            errand: None,
            session: session.into(),
            agent: "Claude".into(),
            claimed_ms: 1,
        };
        assert!(
            mission
                .claim(claim("s1", "Acme — Software Engineer"))
                .await
                .is_ok()
        );
        assert!(
            mission
                .claim(claim("s2", "acme software engineer"))
                .await
                .is_err()
        );
        assert!(
            mission
                .claim(claim("s1", "ACME software-engineer"))
                .await
                .is_ok()
        );
        Ok(())
    }

    #[tokio::test]
    async fn budgets_and_stop_all_halt_agents() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mission = Mission::open(JsonStore::at(dir.path().to_path_buf()));
        let errand = mission
            .report(None, Some("Shop"), status("s1", "Browsing"))
            .await;
        mission
            .update(&errand.id, |errand| errand.budget.max_actions = 2)
            .await;
        assert!(mission.spend_action("s1").await.is_none());
        assert!(mission.spend_action("s1").await.is_none());
        assert!(mission.spend_action("s1").await.is_some());
        let cards = mission.cards(&[]).await;
        assert_eq!(cards[0].status, Status::Stopped);
        let other = mission
            .report(None, Some("Other"), status("s2", "Reading"))
            .await;
        assert_eq!(mission.stop_all("Stopped by you").await, 1);
        assert!(
            mission
                .get(&other.id)
                .await
                .and_then(|e| e.stopped_reason)
                .is_some()
        );
        Ok(())
    }

    #[tokio::test]
    async fn only_an_ended_errand_can_be_removed() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let store = JsonStore::at(dir.path().to_path_buf());
        let mission = Mission::open(store.clone());
        let errand = mission
            .report(None, Some("Shop"), status("s1", "Browsing"))
            .await;
        assert!(!mission.remove(&errand.id).await, "a live errand stays");
        assert!(mission.get(&errand.id).await.is_some());
        mission.stop_all("Stopped by you").await;
        assert!(mission.remove(&errand.id).await);
        assert!(Mission::open(store).get(&errand.id).await.is_none());
        assert!(!mission.remove(&errand.id).await);
        Ok(())
    }
}
