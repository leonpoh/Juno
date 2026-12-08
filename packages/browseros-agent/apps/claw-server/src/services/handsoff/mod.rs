//! Juno's hands-off layer on top of BrowserOS: the consent gate, the Allow inbox and the
//! services the cockpit screens read.
//!
//! ```text
//!  agent ──MCP──► dispatch ─► guards ─► [handsoff::gate] ─► execute ─► effects ─► [handsoff::checks]
//!                                         │ ask: hold + Allow item     │ check page / 403 / 429:
//!                                         │ never: refuse with rule    │   Allow item, agent waits
//!                                         ▼                            ▼
//!                                  AllowInbox ◄──── HTTP /api/v1/handsoff/* ◄──── cockpit screens
//!                                         │ remembered choices
//!                                         ▼
//!                                    RuleStore (rules.json)      ConsentAudit (consent-audit.jsonl)
//!
//!  juno_accounts ─► Accounts (accounts.json): caps + alias + sign-up card; an approved sign-up
//!                   lets the gate pass that site's "Create account" for the same session.
//!  juno_jobs ─► Jobs (jobs.enc, sealed): shortlist card, review card; an approved review card
//!               lets the gate pass that job's Submit for the same session.
//!  juno_pay ─► Payments (payments.enc, sealed): limits, payment card, browser fills the saved card,
//!              the gate lets the shop's pay button through once; payment_cards add/typed fill refused.
//!  every call ─► Agents (agents.json, tokens.json): roster and sub-agent tree; a paused agent, or
//!                one past today's token allowance, is refused by the gate until the person acts.
//!  inbox items carry the exact control (ItemTarget) ─► spotlight ("Show me" in the live tab).
//! ```
//!
//! Scripts (`run`) reach the same gate through `ScriptInnerCallHook::gate_primitive`, so there is
//! no path to a page-changing step that skips the rules.
//!
//! Layout: this service holds the decisions and state; `api/mcp/guards/handsoff_gate.rs`,
//! `api/mcp/effects/handsoff_checks.rs` and `api/http/handsoff.rs` are the thin glue into
//! BrowserOS's dispatch pipeline and the cockpit API.

pub mod accounts;
mod accounts_tool;
pub mod agents;
pub mod allow;
pub mod audit;
#[allow(clippy::too_many_arguments)]
pub mod checks;
pub mod classify;
pub mod gate;
pub mod jobs;
pub mod jobs_tool;
pub mod mission;
pub mod page_tools;
mod page_tools_tool;
mod pay_tool;
pub mod payments;
pub mod profile;
pub mod rules;
pub mod spotlight;
pub mod store;
pub mod tools;
#[cfg(test)]
mod workflows;

use accounts::Accounts;
use agents::Agents;
use allow::AllowInbox;
use audit::ConsentAudit;
use jobs::Jobs;
use mission::Mission;
use page_tools::Recipes;
use payments::Payments;
use profile::ProfileStore;
use rules::RuleStore;
use std::{collections::HashMap, path::Path};
use store::JsonStore;
use tokio::sync::Mutex;

/// Values an agent filled on a page, remembered so an approval card can show "the values that
/// matter" when the same page is submitted. Keyed by page id; cleared when the page's URL changes.
#[derive(Clone, Debug, Default)]
pub struct PageFills {
    pub url: String,
    pub values: Vec<allow::LabelledValue>,
}

pub struct Handsoff {
    pub store: JsonStore,
    pub rules: RuleStore,
    pub inbox: AllowInbox,
    pub audit: ConsentAudit,
    pub mission: Mission,
    pub profile: ProfileStore,
    pub accounts: Accounts,
    pub recipes: Recipes,
    pub jobs: Jobs,
    pub payments: Payments,
    pub agents: Agents,
    fills: Mutex<HashMap<u32, PageFills>>,
}

impl Handsoff {
    #[must_use]
    pub fn open(root: &Path) -> Self {
        Self::with_store(JsonStore::new(root))
    }

    #[must_use]
    pub fn with_store(store: JsonStore) -> Self {
        Self {
            rules: RuleStore::open(store.clone()),
            inbox: AllowInbox::new(),
            audit: ConsentAudit::new(store.clone()),
            mission: Mission::open(store.clone()),
            profile: ProfileStore::open(store.clone()),
            accounts: Accounts::open(store.clone()),
            recipes: Recipes::open(store.clone()),
            jobs: Jobs::open(store.clone()),
            payments: Payments::open(store.clone()),
            agents: Agents::open(store.clone()),
            store,
            fills: Mutex::new(HashMap::new()),
        }
    }

    /// The errand an agent session works for, so errand-scoped rules and budgets apply. Agents
    /// join an errand through their structured status reports.
    pub async fn errand_for_session(&self, session: &str) -> Option<String> {
        self.mission
            .errand_of_session(session)
            .await
            .map(|errand| errand.id)
    }

    /// The person's decision on an inbox item, with the follow-ups that belong to the decision
    /// itself: an approved "more tokens today" grants the allowance, so the agent resumes.
    pub async fn decide(
        &self,
        id: &str,
        decision: &allow::ItemDecision,
    ) -> Option<allow::AllowItem> {
        let item = self.inbox.decide(id, decision).await?;
        if item.kind == allow::ItemKind::Approve
            && decision.action == allow::DecisionAction::Approve
            && item.fingerprint.starts_with(tools::TOKENS_PREFIX)
        {
            for agent in &item.agents {
                self.agents.grant_more(agent).await;
            }
            self.inbox.consume(&item.id).await;
        }
        Some(item)
    }

    /// Saves an answer the person gave in the Allow inbox, so the question is never asked again.
    pub async fn remember_answer(&self, question: &str, answer: &str) {
        if let Err(error) = self.profile.save_answer(question, answer).await {
            tracing::warn!(%error, "could not save an answer to the answer bank");
        }
    }

    pub async fn note_fill(&self, page: u32, url: &str, label: String, value: String) {
        let mut fills = self.fills.lock().await;
        let entry = fills.entry(page).or_default();
        if entry.url != url {
            *entry = PageFills {
                url: url.to_string(),
                values: Vec::new(),
            };
        }
        entry.values.retain(|existing| existing.label != label);
        entry.values.push(allow::LabelledValue { label, value });
    }

    pub async fn fills_for(&self, page: u32, url: &str) -> Vec<allow::LabelledValue> {
        self.fills
            .lock()
            .await
            .get(&page)
            .filter(|fills| fills.url == url)
            .map(|fills| fills.values.clone())
            .unwrap_or_default()
    }
}
