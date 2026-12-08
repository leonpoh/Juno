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
//!  browser results ─► untrusted::scan: instruction-like page text is flagged to the agent, the
//!                     person gets an Update, and off-errand steps are held for a while.
//!  browser results ─► mail::mask: one-time codes are cut out and held in memory; juno_code fill
//!                     types one only on a site its email named. juno_mail draft ─► Approve card;
//!                     approval lets the mail site's Send through once, for exactly that text.
//!  juno_files / download / upload ─► files::Files (files.json + files/): agents upload only the
//!                     person's CVs and documents written for them; the card previews the file.
//!  juno_settings ─► settings: any setting (rules, limits, allowances, site permissions) changes
//!                     only from the person's Approve card, logged with its undo. Agents are refused
//!                     on Juno's, extension and browser-internal pages (settings::protected_page).
//!  juno_watch ─► watch::Watches (watches.json): Juno checks pages and clocks in a background tab
//!                     (api/handsoff_watch_runner.rs), no model involved; only news becomes a hit.
//!  juno_memory ─► memory::Memory (memory.json): agents' notes per site/errand, no secrets, shown
//!                     to the person. juno_resume ─► Mission::resume moves an unfinished errand, its
//!                     claims and jobs to the agent's new session after a restart.
//!  irreversible step let through ─► proof::Proofs (proofs.json + proofs/): the page afterwards,
//!                     its confirmation lines and a screenshot; the person's Undo asks an agent.
//!  every browser call ─► agent_profiles: an agent or errand the person gave its own browser
//!                     profile works only there (checked in handsoff_gate before the gate).
//!  every step but a read ─► steps::Steps (steps.jsonl): what, which element, outcome, and the
//!                     agent's reported step and why, for Activity ("Show me" rings the element).
//!  juno_calendar ─► calendar::Calendar (calendar.json): holds go on only from the person's card,
//!                     agents see others' plans as Busy; reminders ride the watch runner's tick.
//!  minute timer ─► sync::Sync: a sealed file per computer in a folder the person already syncs
//!                     (iCloud, Dropbox, OneDrive, Drive); rules, profile, jobs, notes, calendar and
//!                     more merge three-way, so each of their computers is the same Juno.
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
pub mod agent_profiles;
pub mod agents;
pub mod allow;
pub mod audit;
#[allow(clippy::too_many_arguments)]
pub mod calendar;
mod calendar_tool;
pub mod checks;
pub mod classify;
pub mod files;
mod files_tool;
pub mod gate;
pub mod jobs;
pub mod jobs_tool;
pub mod mail;
mod mail_tool;
pub mod memory;
mod memory_tool;
pub mod mission;
pub mod page_tools;
mod page_tools_tool;
mod pay_tool;
pub mod payments;
pub mod profile;
pub mod proof;
mod proof_tool;
pub mod rules;
pub mod settings;
mod settings_tool;
pub mod spotlight;
pub mod steps;
pub mod store;
pub mod sync;
pub mod tools;
pub mod untrusted;
pub mod watch;
mod watch_tool;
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
use untrusted::Untrusted;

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
    pub untrusted: Untrusted,
    pub mail: mail::Mail,
    pub files: files::Files,
    pub settings: settings::Settings,
    pub watches: watch::Watches,
    pub memory: memory::Memory,
    pub calendar: calendar::Calendar,
    pub proofs: proof::Proofs,
    pub browser_profiles: agent_profiles::ProfileAssignments,
    pub steps: steps::Steps,
    pub sync: sync::Sync,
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
            untrusted: Untrusted::default(),
            mail: mail::Mail::default(),
            files: files::Files::open(store.clone()),
            settings: settings::Settings::open(store.clone()),
            watches: watch::Watches::open(store.clone()),
            memory: memory::Memory::open(store.clone()),
            calendar: calendar::Calendar::open(store.clone()),
            proofs: proof::Proofs::open(store.clone()),
            browser_profiles: agent_profiles::ProfileAssignments::open(store.clone()),
            steps: steps::Steps::open(store.clone()),
            sync: sync::Sync::open(store.clone()),
            store,
            fills: Mutex::new(HashMap::new()),
        }
        .with_sync_device()
    }

    /// With device sync on, watches made on other computers are left to them from the start.
    fn with_sync_device(self) -> Self {
        self.watches.set_me(self.sync.device_if_on());
        self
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

    /// A browser result contained instruction-like text: mark the session so off-errand steps
    /// are held, record it, and tell the person once per passage (an Update; nothing to do).
    pub async fn note_untrusted(
        &self,
        session: &str,
        agent: &str,
        url: Option<&str>,
        findings: &[untrusted::Finding],
    ) {
        let Some(finding) = findings.first() else {
            return;
        };
        let site = url.and_then(store::site_of);
        let new = self
            .untrusted
            .taint(
                session,
                site.clone(),
                url.map(str::to_string),
                finding.clone(),
            )
            .await;
        if !new {
            return;
        }
        let where_ = site.clone().unwrap_or_else(|| "A page".into());
        let mut record = audit::AuditRecord::new(
            audit::AuditEvent::PageInstructions,
            format!("{where_}: \"{}\" ({})", finding.quote, finding.why),
            "browser",
        );
        record.site = site.clone();
        record.agent = Some(agent.to_string());
        record.session = Some(session.to_string());
        self.audit.record(&record);
        let errand = self.errand_for_session(session).await;
        self.inbox
            .post_update(
                format!("instructions:{session}:{}", finding.quote),
                format!(
                    "{} tried to give your agent instructions",
                    site.as_deref().map_or_else(|| "A page".to_string(), checks::site_name)
                ),
                Some(format!(
                    "\"{}\" It {}. Your agent was told it's untrusted page text, and anything it does next outside the errand will wait for your OK.",
                    finding.quote, finding.why
                )),
                site,
                errand,
                agent,
            )
            .await;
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
