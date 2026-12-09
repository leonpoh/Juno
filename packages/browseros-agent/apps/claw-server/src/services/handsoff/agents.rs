//! The agent roster and token budgets: who is driving Juno, what each may spend, and the
//! sub-agent tree.
//!
//! Every MCP client that calls Juno is listed here by the name it reports (its agent label). A
//! sub-agent reports a path, `claude/researcher`, and sits under its parent. Three rules hold
//! the tree together:
//!
//! - **A sub-agent never exceeds its parent.** Pausing or removing an agent stops its sub-agents;
//!   a sub-agent's token allowance is capped by every ancestor's, and a parent's spend includes
//!   its sub-agents'.
//! - **Tokens are a budget like money.** Agents report what they used through `juno_status`
//!   (`tokens`). Past the day's allowance the agent's page work stops and an Approve item asks the
//!   person for one more allowance; nothing is silently overspent. Usage on a flat subscription
//!   (`metered: false`) is listed but never limited, shown as "not metered here".
//! - **The person's controls are enforced by the gate**, like rules: a paused agent's next page
//!   action is refused, whatever the agent intends.
//!
//! Stored in `handsoff/agents.json` (roster, limits) and `handsoff/tokens.json` (the last 30 days
//! of reports). Days are UTC days.

use super::store::{JsonStore, now_ms};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tokio::sync::Mutex;

const AGENTS_FILE: &str = "agents.json";
const TOKENS_FILE: &str = "tokens.json";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const KEEP_DAYS: i64 = 30;

/// The default daily allowance for a new top-level agent: generous for errands, small enough
/// that a runaway loop is caught the same day. The person changes it on the Agents page.
pub const DEFAULT_DAILY_TOKENS: u64 = 2_000_000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenLimits {
    /// Tokens per day, this agent and its sub-agents together. `None`: no limit of its own
    /// (an ancestor's still applies).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_day: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRecord {
    pub name: String,
    pub first_seen_ms: i64,
    pub last_seen_ms: i64,
    #[serde(default)]
    pub paused: bool,
    /// Removed by the person: refused everywhere until restored.
    #[serde(default)]
    pub removed: bool,
    #[serde(default)]
    pub limits: TokenLimits,
    /// Extra allowance granted today from an Approve item, keyed by UTC day.
    #[serde(default)]
    pub extra: BTreeMap<i64, u64>,
}

/// One usage report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUse {
    pub at_ms: i64,
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<String>,
    pub input: u64,
    pub output: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// False for a flat subscription: listed, never limited.
    pub metered: bool,
}

impl TokenUse {
    #[must_use]
    pub fn total(&self) -> u64 {
        self.input.saturating_add(self.output)
    }
}

/// The roster as the Agents page shows it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentView {
    #[serde(flatten)]
    pub record: AgentRecord,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub children: Vec<String>,
    /// Metered tokens used today, sub-agents included.
    pub tokens_today: u64,
    /// Tokens reported on a flat subscription today ("not metered here").
    pub unmetered_today: u64,
    /// The allowance in force today (the tightest along the tree, plus grants).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowance_today: Option<u64>,
    /// Why page work is stopped, if it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
}

/// After a report: where the agent stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenStanding {
    pub used_today: u64,
    pub allowance: Option<u64>,
    pub over: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    agents: BTreeMap<String, AgentRecord>,
}

pub struct Agents {
    store: JsonStore,
    state: Mutex<(Saved, Vec<TokenUse>)>,
}

/// One agent however its app spells it: "Claude Code", "claude-code" and "claude" are all the
/// same Claude, so they share one roster entry, one allowance and one pause.
fn key(name: &str) -> String {
    let name = name.trim().to_ascii_lowercase();
    let (top, rest) = match name.split_once('/') {
        Some((top, rest)) => (top.to_string(), Some(rest.to_string())),
        None => (name.clone(), None),
    };
    let flat: String = top.chars().filter(char::is_ascii_alphanumeric).collect();
    let top = if flat.starts_with("claude") {
        "claude".to_string()
    } else {
        top
    };
    match rest {
        Some(rest) => format!("{top}/{rest}"),
        None => top,
    }
}

/// How a top-level agent is shown: "Claude" for every spelling of Claude, else as it named itself.
fn display_name(name: &str) -> String {
    if key(name) == "claude" {
        "Claude".to_string()
    } else {
        name.to_string()
    }
}

/// Folds entries saved under older spellings into one: the earliest first sighting, the latest
/// last one, paused if any was, and removed only if every one was.
fn merge_spellings(saved: Saved) -> Saved {
    let mut agents: BTreeMap<String, AgentRecord> = BTreeMap::new();
    for (id, record) in saved.agents {
        let id = key(&id);
        match agents.get_mut(&id) {
            Some(kept) => {
                kept.first_seen_ms = kept.first_seen_ms.min(record.first_seen_ms);
                kept.last_seen_ms = kept.last_seen_ms.max(record.last_seen_ms);
                kept.paused |= record.paused;
                kept.removed &= record.removed;
            }
            None => {
                let mut record = record;
                if parent_of(&id).is_none() {
                    record.name = display_name(&record.name);
                }
                agents.insert(id, record);
            }
        }
    }
    Saved { agents }
}

/// `claude/researcher/web` -> `claude/researcher`.
#[must_use]
pub fn parent_of(name: &str) -> Option<String> {
    name.rsplit_once('/')
        .map(|(parent, _)| parent.to_string())
        .filter(|parent| !parent.is_empty())
}

/// The agent and each ancestor, nearest first.
fn lineage(name: &str) -> Vec<String> {
    let mut out = vec![key(name)];
    let mut current = key(name);
    while let Some(parent) = parent_of(&current) {
        out.push(parent.clone());
        current = parent;
    }
    out
}

fn is_under(name: &str, ancestor: &str) -> bool {
    let (name, ancestor) = (key(name), key(ancestor));
    name == ancestor || name.starts_with(&format!("{ancestor}/"))
}

#[must_use]
pub fn day_of(ms: i64) -> i64 {
    ms.div_euclid(DAY_MS)
}

impl Agents {
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let saved = store
            .load::<Saved>(AGENTS_FILE)
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "agents file is unreadable; starting an empty roster");
                None
            })
            .unwrap_or_default();
        let saved = merge_spellings(saved);
        let uses = store
            .load::<Vec<TokenUse>>(TOKENS_FILE)
            .ok()
            .flatten()
            .unwrap_or_default();
        Self {
            store,
            state: Mutex::new((saved, uses)),
        }
    }

    fn save(&self, saved: &Saved) {
        if let Err(error) = self.store.save(AGENTS_FILE, saved) {
            tracing::warn!(%error, "could not save the agent roster");
        }
    }

    /// Notes that an agent called Juno, adding it (and any missing ancestor) to the roster. A new
    /// top-level agent gets the default daily allowance; a new sub-agent inherits its parent's.
    pub async fn seen(&self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let now = now_ms();
        let mut state = self.state.lock().await;
        let mut added = false;
        for (depth, id) in lineage(name).into_iter().enumerate() {
            let display = if depth == 0 {
                if parent_of(&id).is_none() {
                    display_name(name)
                } else {
                    name.to_string()
                }
            } else {
                id.clone()
            };
            match state.0.agents.get_mut(&id) {
                Some(record) => {
                    if depth == 0 {
                        record.last_seen_ms = now;
                    }
                }
                None => {
                    let top = parent_of(&id).is_none();
                    state.0.agents.insert(
                        id,
                        AgentRecord {
                            name: display,
                            first_seen_ms: now,
                            last_seen_ms: now,
                            paused: false,
                            removed: false,
                            limits: TokenLimits {
                                per_day: top.then_some(DEFAULT_DAILY_TOKENS),
                            },
                            extra: BTreeMap::new(),
                        },
                    );
                    added = true;
                }
            }
        }
        // Last-seen changes are frequent; only a new agent is written straight away.
        if added {
            self.save(&state.0);
        }
    }

    /// Why this agent may not act now, if it may not: it or an ancestor is paused or removed, or
    /// the day's metered tokens are spent.
    pub async fn stopped(&self, name: &str) -> Option<String> {
        let state = self.state.lock().await;
        Self::stopped_in(&state.0, &state.1, name, now_ms())
    }

    fn stopped_in(saved: &Saved, uses: &[TokenUse], name: &str, now: i64) -> Option<String> {
        for id in lineage(name) {
            let Some(record) = saved.agents.get(&id) else {
                continue;
            };
            let who = if key(name) == id {
                "This agent".to_string()
            } else {
                format!("Its parent agent {}", record.name)
            };
            if record.removed {
                return Some(format!(
                    "{who} was removed from Juno by the person. Stop; do no more page work."
                ));
            }
            if record.paused {
                return Some(format!(
                    "{who} is paused by the person. Stop page work until they resume it."
                ));
            }
        }
        let standing = Self::standing_in(saved, uses, name, now);
        standing.over.then(|| {
            format!(
                "Today's token allowance is used up ({} of {}). The person has been asked for more in Juno's Inbox; page work waits until then.",
                standing.used_today,
                standing.allowance.unwrap_or_default()
            )
        })
    }

    /// Today's allowance along the tree: each ancestor's limit counts its whole subtree, and the
    /// agent is over when any level is over.
    fn standing_in(saved: &Saved, uses: &[TokenUse], name: &str, now: i64) -> TokenStanding {
        let today = day_of(now);
        let used_under = |ancestor: &str| -> u64 {
            uses.iter()
                .filter(|u| u.metered && day_of(u.at_ms) == today && is_under(&u.agent, ancestor))
                .map(TokenUse::total)
                .sum()
        };
        let mut tightest: Option<(u64, u64)> = None; // (headroom, allowance)
        let mut over = false;
        for id in lineage(name) {
            let Some(record) = saved.agents.get(&id) else {
                continue;
            };
            let Some(limit) = record.limits.per_day else {
                continue;
            };
            let allowance = limit.saturating_add(record.extra.get(&today).copied().unwrap_or(0));
            let used = used_under(&id);
            over |= used >= allowance;
            let headroom = allowance.saturating_sub(used);
            if tightest.is_none_or(|(best, _)| headroom < best) {
                tightest = Some((headroom, allowance));
            }
        }
        TokenStanding {
            used_today: used_under(&key(name)),
            allowance: tightest.map(|(_, allowance)| allowance),
            over,
        }
    }

    /// Records a usage report and says where the agent stands.
    pub async fn record_tokens(&self, report: TokenUse) -> TokenStanding {
        let now = report.at_ms;
        let mut state = self.state.lock().await;
        state.1.push(report.clone());
        let oldest = day_of(now) - KEEP_DAYS;
        state.1.retain(|u| day_of(u.at_ms) >= oldest);
        if let Err(error) = self.store.save(TOKENS_FILE, &state.1) {
            tracing::warn!(%error, "could not save token usage");
        }
        Self::standing_in(&state.0, &state.1, &report.agent, now)
    }

    /// The person allowed one more day's allowance: added to the tightest limit along the tree
    /// that is over, so the agent can carry on today.
    pub async fn grant_more(&self, name: &str) {
        let now = now_ms();
        let today = day_of(now);
        let mut state = self.state.lock().await;
        let (saved, uses) = &mut *state;
        for id in lineage(name) {
            let used: u64 = uses
                .iter()
                .filter(|u| u.metered && day_of(u.at_ms) == today && is_under(&u.agent, &id))
                .map(TokenUse::total)
                .sum();
            if let Some(record) = saved.agents.get_mut(&id)
                && let Some(limit) = record.limits.per_day
            {
                let extra = record.extra.entry(today).or_insert(0);
                if used >= limit.saturating_add(*extra) {
                    *extra = extra.saturating_add(limit);
                }
                record.extra.retain(|day, _| *day >= today - 1);
            }
        }
        self.save(saved);
    }

    /// Changes from the Agents page. Returns the record, or `None` for an unknown agent.
    pub async fn update(
        &self,
        name: &str,
        change: impl FnOnce(&mut AgentRecord),
    ) -> Option<AgentRecord> {
        let mut state = self.state.lock().await;
        let record = state.0.agents.get_mut(&key(name))?;
        change(record);
        let record = record.clone();
        self.save(&state.0);
        Some(record)
    }

    /// The roster, parents before their sub-agents.
    pub async fn roster(&self) -> Vec<AgentView> {
        let now = now_ms();
        let today = day_of(now);
        let state = self.state.lock().await;
        let (saved, uses) = &*state;
        saved
            .agents
            .iter()
            .map(|(id, record)| {
                let children = saved
                    .agents
                    .keys()
                    .filter(|other| parent_of(other).as_deref() == Some(id.as_str()))
                    .cloned()
                    .collect();
                let today_under = |metered: bool| -> u64 {
                    uses.iter()
                        .filter(|u| {
                            u.metered == metered
                                && day_of(u.at_ms) == today
                                && is_under(&u.agent, id)
                        })
                        .map(TokenUse::total)
                        .sum()
                };
                AgentView {
                    record: record.clone(),
                    parent: parent_of(id),
                    children,
                    tokens_today: today_under(true),
                    unmetered_today: today_under(false),
                    allowance_today: Self::standing_in(saved, uses, id, now).allowance,
                    stopped: Self::stopped_in(saved, uses, id, now),
                }
            })
            .collect()
    }

    /// Usage reports, newest first, for the Spending page's token ledger.
    pub async fn ledger(&self, limit: usize) -> Vec<TokenUse> {
        let state = self.state.lock().await;
        state.1.iter().rev().take(limit).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agents() -> (tempfile::TempDir, Agents) {
        let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let agents = Agents::open(JsonStore::at(dir.path().to_path_buf()));
        (dir, agents)
    }

    fn used(agent: &str, tokens: u64, metered: bool) -> TokenUse {
        TokenUse {
            at_ms: now_ms(),
            agent: agent.into(),
            errand: None,
            input: tokens,
            output: 0,
            model: None,
            metered,
        }
    }

    #[tokio::test]
    async fn pausing_a_parent_stops_its_sub_agents() {
        let (_dir, agents) = agents();
        agents.seen("Claude/researcher").await;
        assert!(agents.stopped("claude/researcher").await.is_none());
        agents.update("claude", |agent| agent.paused = true).await;
        let reason = agents
            .stopped("Claude/researcher")
            .await
            .unwrap_or_default();
        assert!(reason.contains("parent agent"), "{reason}");
        agents.update("claude", |agent| agent.paused = false).await;
        agents
            .update("claude/researcher", |agent| agent.removed = true)
            .await;
        assert!(agents.stopped("claude").await.is_none());
        assert!(agents.stopped("claude/researcher").await.is_some());
    }

    #[tokio::test]
    async fn a_sub_agent_never_exceeds_its_parent_and_more_is_granted_by_the_person() {
        let (_dir, agents) = agents();
        agents.seen("claude/researcher").await;
        agents
            .update("claude", |agent| agent.limits.per_day = Some(1_000))
            .await;
        // The sub-agent asks for more than its parent has: the parent's cap wins.
        agents
            .update("claude/researcher", |agent| {
                agent.limits.per_day = Some(5_000)
            })
            .await;
        agents.record_tokens(used("claude", 600, true)).await;
        let standing = agents
            .record_tokens(used("claude/researcher", 500, true))
            .await;
        assert!(standing.over);
        assert_eq!(standing.allowance, Some(1_000));
        assert!(agents.stopped("claude/researcher").await.is_some());
        assert!(agents.stopped("claude").await.is_some());
        // Unmetered (subscription) usage is listed but never limited.
        let (_dir2, flat) = self::agents();
        flat.seen("claude").await;
        flat.update("claude", |agent| agent.limits.per_day = Some(10))
            .await;
        assert!(
            !flat
                .record_tokens(used("claude", 1_000_000, false))
                .await
                .over
        );
        // The person allows more: work resumes today.
        agents.grant_more("claude/researcher").await;
        assert!(agents.stopped("claude/researcher").await.is_none());
        let roster = agents.roster().await;
        let claude = roster
            .iter()
            .find(|view| view.record.name == "claude")
            .unwrap_or_else(|| unreachable!());
        assert_eq!(claude.tokens_today, 1_100);
        assert_eq!(claude.children, vec!["claude/researcher".to_string()]);
    }

    #[tokio::test]
    async fn every_spelling_of_claude_is_one_agent() {
        let (_dir, agents) = agents();
        agents.seen("claude-code").await;
        agents.seen("Claude Code").await;
        agents.seen("claude").await;
        let roster = agents.roster().await;
        assert_eq!(roster.len(), 1);
        assert_eq!(roster[0].record.name, "Claude");
        assert!(
            agents
                .update("Claude Code", |agent| agent.paused = true)
                .await
                .is_some()
        );
        assert!(agents.stopped("claude").await.is_some());
    }

    #[test]
    fn older_spellings_merge_and_stay_removed_only_if_all_were() {
        let record = |name: &str, removed: bool| AgentRecord {
            name: name.into(),
            first_seen_ms: 1,
            last_seen_ms: 2,
            paused: false,
            removed,
            limits: TokenLimits::default(),
            extra: BTreeMap::new(),
        };
        let mut saved = Saved::default();
        saved
            .agents
            .insert("claude-code".into(), record("claude-code", true));
        saved
            .agents
            .insert("claude code".into(), record("Claude Code", false));
        saved.agents.insert("codex".into(), record("Codex", true));
        let merged = merge_spellings(saved);
        assert_eq!(merged.agents.len(), 2);
        assert_eq!(merged.agents["claude"].name, "Claude");
        assert!(!merged.agents["claude"].removed);
        assert!(merged.agents["codex"].removed);
    }

    #[tokio::test]
    async fn the_roster_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let store = JsonStore::at(dir.path().to_path_buf());
        Agents::open(store.clone()).seen("Claude").await;
        let reopened = Agents::open(store);
        let roster = reopened.roster().await;
        assert_eq!(roster.len(), 1);
        assert_eq!(roster[0].record.name, "Claude");
        assert_eq!(roster[0].record.limits.per_day, Some(DEFAULT_DAILY_TOKENS));
    }
}
