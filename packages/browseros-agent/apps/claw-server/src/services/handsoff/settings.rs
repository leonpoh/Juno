//! Settings agents may change, only with the person's approval, each one undoable.
//!
//! Agents can ask to change any of Juno's own settings (rules, spending limits, token allowances,
//! sign-up caps) and the browser's per-site permissions. They can never make the change
//! themselves: the request becomes an Approve card showing the setting, its current value and the
//! new one, and only the person's approval applies it. Every applied change is logged with its
//! inverse, so the person can undo it in one tap.
//!
//! What keeps the approval the person's own is enforced elsewhere: the gate refuses agents on
//! Juno's pages, extension pages and the browser's internal pages (`protected_page`), and the
//! handsoff HTTP API only answers Juno's app, never a web page.
//!
//! ```text
//!   juno_settings request ─► describe (validate, old → new) ─► Approve card ("Just this once")
//!          approved ─► apply ─► changes log (settings-changes.json) with the inverse change
//!   person: POST /api/v1/handsoff/settings/{id}/undo ─► apply(inverse), marked undone
//! ```

use super::{
    Handsoff,
    classify::ActionKind,
    payments::format_amount,
    rules::{Effect, Rule, RuleAction, RuleSource, Scope},
    store::{JsonStore, now_ms, site_of},
};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

const CHANGES_FILE: &str = "settings-changes.json";

/// Site permissions an agent may ask for, as CDP names them.
pub const SITE_PERMISSIONS: [&str; 6] = [
    "geolocation",
    "notifications",
    "videoCapture",
    "audioCapture",
    "clipboardReadWrite",
    "midi",
];

/// One change to a setting. The same type describes the inverse kept for undo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "setting")]
pub enum Change {
    /// Spending limits, in minor units; `None` keeps the current value.
    #[serde(rename_all = "camelCase")]
    SpendingLimits {
        per_payment: Option<i64>,
        per_day: Option<i64>,
        per_errand: Option<i64>,
    },
    /// An agent's daily token allowance; `None` removes its own limit.
    #[serde(rename_all = "camelCase")]
    TokenAllowance { agent: String, per_day: Option<u64> },
    /// Sign-up caps.
    #[serde(rename_all = "camelCase")]
    SignupCaps {
        per_day: Option<u32>,
        per_site: Option<u32>,
    },
    /// Adds or replaces the rule for one kind of step in one scope.
    #[serde(rename_all = "camelCase")]
    Rule {
        kind: ActionKind,
        effect: Effect,
        scope: Scope,
    },
    #[serde(rename_all = "camelCase")]
    RemoveRule { id: String },
    /// Puts a rule back exactly as it was (the inverse of a removal or replacement).
    #[serde(rename_all = "camelCase")]
    RestoreRule { rule: Rule },
    /// A browser permission for one site: granted, denied or prompt.
    #[serde(rename_all = "camelCase")]
    SitePermission {
        site: String,
        permission: String,
        value: String,
    },
}

/// What a card shows for a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Described {
    pub headline: String,
    pub setting: String,
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeRecord {
    pub id: String,
    pub at_ms: i64,
    pub agent: String,
    pub setting: String,
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    pub change: Change,
    pub undo: Change,
    #[serde(default)]
    pub undone: bool,
}

pub struct Settings {
    store: JsonStore,
    log: Mutex<Vec<ChangeRecord>>,
}

fn effect_word(effect: Effect) -> &'static str {
    match effect {
        Effect::Allow => "allowed",
        Effect::Ask => "ask me first",
        Effect::Never => "never",
    }
}

fn scope_words(scope: &Scope) -> String {
    match scope {
        Scope::All => "everyone, everywhere".into(),
        Scope::Agent { agent } => format!("{agent}, everywhere"),
        Scope::Site { site } => format!("on {site}"),
        Scope::Errand { errand } => format!("in errand {errand}"),
    }
}

fn rule_label(kind: ActionKind, effect: Effect, scope: &Scope) -> String {
    format!(
        "{} ({}): {}",
        kind.label(),
        scope_words(scope),
        effect_word(effect)
    )
}

fn tokens(per_day: Option<u64>) -> String {
    per_day.map_or_else(
        || "No limit of its own".into(),
        |n| {
            let digits = n.to_string();
            let mut out = String::new();
            for (i, c) in digits.chars().enumerate() {
                if i > 0 && (digits.len() - i) % 3 == 0 {
                    out.push(',');
                }
                out.push(c);
            }
            format!("{out} tokens a day")
        },
    )
}

/// The origin a site permission applies to: `https://` plus the host.
#[must_use]
pub fn origin_of(site: &str) -> Option<String> {
    let host = site_of(site).or_else(|| site_of(&format!("https://{site}")))?;
    Some(format!("https://{host}"))
}

impl Settings {
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let log = store
            .load::<Vec<ChangeRecord>>(CHANGES_FILE)
            .ok()
            .flatten()
            .unwrap_or_default();
        Self {
            store,
            log: Mutex::new(log),
        }
    }

    pub async fn log(&self) -> Vec<ChangeRecord> {
        self.log.lock().await.clone()
    }

    async fn push(&self, record: ChangeRecord) {
        let mut log = self.log.lock().await;
        log.push(record);
        if let Err(error) = self.store.save(CHANGES_FILE, &*log) {
            tracing::warn!(%error, "could not save the settings change log");
        }
    }

    async fn mark_undone(&self, id: &str) -> Option<ChangeRecord> {
        let mut log = self.log.lock().await;
        let record = log
            .iter_mut()
            .find(|record| record.id == id && !record.undone)?;
        record.undone = true;
        let record = record.clone();
        if let Err(error) = self.store.save(CHANGES_FILE, &*log) {
            tracing::warn!(%error, "could not save the settings change log");
        }
        Some(record)
    }
}

/// Checks a change and says what it would do, without doing it.
pub async fn describe(handsoff: &Handsoff, change: &Change) -> Result<Described, String> {
    match change {
        Change::SpendingLimits {
            per_payment,
            per_day,
            per_errand,
        } => {
            let limits = handsoff.payments.ledger().await.limits;
            if [per_payment, per_day, per_errand]
                .iter()
                .any(|value| value.is_some_and(|value| value < 0))
            {
                return Err("Limits can't be negative.".into());
            }
            if per_payment.is_none() && per_day.is_none() && per_errand.is_none() {
                return Err("Name at least one limit to change.".into());
            }
            let show = |a: i64, b: i64, c: i64| {
                format!(
                    "{} a payment, {} a day, {} an errand",
                    format_amount(a, &limits.currency),
                    format_amount(b, &limits.currency),
                    format_amount(c, &limits.currency)
                )
            };
            Ok(Described {
                headline: "Change your spending limits?".into(),
                setting: "Spending limits".into(),
                from: show(limits.per_payment, limits.per_day, limits.per_errand),
                to: show(
                    per_payment.unwrap_or(limits.per_payment),
                    per_day.unwrap_or(limits.per_day),
                    per_errand.unwrap_or(limits.per_errand),
                ),
            })
        }
        Change::TokenAllowance { agent, per_day } => {
            let roster = handsoff.agents.roster().await;
            let Some(current) = roster.iter().find(|view| view.record.name == *agent) else {
                return Err(format!("No agent called {agent}."));
            };
            Ok(Described {
                headline: format!("Change {agent}'s token allowance?"),
                setting: format!("Token allowance for {agent}"),
                from: tokens(current.record.limits.per_day),
                to: tokens(*per_day),
            })
        }
        Change::SignupCaps { per_day, per_site } => {
            if per_day.is_none() && per_site.is_none() {
                return Err("Name at least one cap to change.".into());
            }
            let caps = handsoff.accounts.settings().await.caps;
            let show = |day: u32, site: u32| format!("{day} sign-ups a day, {site} per site");
            Ok(Described {
                headline: "Change your sign-up limits?".into(),
                setting: "Sign-up limits".into(),
                from: show(caps.per_day, caps.per_site),
                to: show(
                    per_day.unwrap_or(caps.per_day),
                    per_site.unwrap_or(caps.per_site),
                ),
            })
        }
        Change::Rule {
            kind,
            effect,
            scope,
        } => {
            if *kind == ActionKind::Read {
                return Err("Reading pages is always allowed; there's nothing to change.".into());
            }
            let existing = handsoff
                .rules
                .list()
                .await
                .into_iter()
                .find(|rule| rule.scope == *scope && rule.action == RuleAction::Kind(*kind));
            Ok(Described {
                headline: format!("Change a rule: {} {}?", kind.label(), scope_words(scope)),
                setting: format!("{} ({})", kind.label(), scope_words(scope)),
                from: existing.map_or_else(
                    || "No rule of its own (a wider rule applies)".into(),
                    |rule| effect_word(rule.effect).to_string(),
                ),
                to: effect_word(*effect).to_string(),
            })
        }
        Change::RemoveRule { id } => {
            let Some(rule) = handsoff
                .rules
                .list()
                .await
                .into_iter()
                .find(|rule| rule.id == *id)
            else {
                return Err(format!("No rule {id}."));
            };
            if rule.source == RuleSource::Default {
                return Err(
                    "Juno's default rules can't be removed, only overridden with a rule of their own.".into(),
                );
            }
            Ok(Described {
                headline: format!("Remove the rule \"{}\"?", rule.label),
                setting: rule.label.clone(),
                from: "On".into(),
                to: "Removed".into(),
            })
        }
        Change::RestoreRule { rule } => Ok(Described {
            headline: format!("Put back the rule \"{}\"?", rule.label),
            setting: rule.label.clone(),
            from: "Changed".into(),
            to: effect_word(rule.effect).to_string(),
        }),
        Change::SitePermission {
            site,
            permission,
            value,
        } => {
            if !SITE_PERMISSIONS.contains(&permission.as_str()) {
                return Err(format!(
                    "Permission must be one of {}.",
                    SITE_PERMISSIONS.join(", ")
                ));
            }
            if !["granted", "denied", "prompt"].contains(&value.as_str()) {
                return Err("Value must be granted, denied or prompt.".into());
            }
            let Some(origin) = origin_of(site) else {
                return Err(format!("{site} isn't a site."));
            };
            let words = match permission.as_str() {
                "geolocation" => "your location",
                "notifications" => "notifications",
                "videoCapture" => "your camera",
                "audioCapture" => "your microphone",
                "clipboardReadWrite" => "your clipboard",
                _ => "MIDI devices",
            };
            Ok(Described {
                headline: format!("Let {origin} use {words}?"),
                setting: format!("{origin}: {words}"),
                from: "As the browser has it now".into(),
                to: match value.as_str() {
                    "granted" => "Allowed",
                    "denied" => "Blocked",
                    _ => "Ask each time",
                }
                .into(),
            })
        }
    }
}

/// Makes the change and returns the change that undoes it. Only called after the person approved
/// (or, for an undo, asked for it).
pub async fn apply(
    handsoff: &Handsoff,
    change: &Change,
    browser: Option<&browseros_core::BrowserView>,
) -> Result<Change, String> {
    match change {
        Change::SpendingLimits {
            per_payment,
            per_day,
            per_errand,
        } => {
            let mut limits = handsoff.payments.ledger().await.limits;
            let undo = Change::SpendingLimits {
                per_payment: Some(limits.per_payment),
                per_day: Some(limits.per_day),
                per_errand: Some(limits.per_errand),
            };
            limits.per_payment = per_payment.unwrap_or(limits.per_payment);
            limits.per_day = per_day.unwrap_or(limits.per_day);
            limits.per_errand = per_errand.unwrap_or(limits.per_errand);
            handsoff.payments.set_limits(limits).await;
            Ok(undo)
        }
        Change::TokenAllowance { agent, per_day } => {
            let mut before = None;
            handsoff
                .agents
                .update(agent, |record| {
                    before = Some(record.limits.per_day);
                    record.limits.per_day = *per_day;
                })
                .await
                .ok_or_else(|| format!("No agent called {agent}."))?;
            Ok(Change::TokenAllowance {
                agent: agent.clone(),
                per_day: before.flatten(),
            })
        }
        Change::SignupCaps { per_day, per_site } => {
            let mut settings = handsoff.accounts.settings().await;
            let undo = Change::SignupCaps {
                per_day: Some(settings.caps.per_day),
                per_site: Some(settings.caps.per_site),
            };
            settings.caps.per_day = per_day.unwrap_or(settings.caps.per_day);
            settings.caps.per_site = per_site.unwrap_or(settings.caps.per_site);
            handsoff.accounts.set_settings(settings).await;
            Ok(undo)
        }
        Change::Rule {
            kind,
            effect,
            scope,
        } => {
            let existing = handsoff
                .rules
                .list()
                .await
                .into_iter()
                .find(|rule| rule.scope == *scope && rule.action == RuleAction::Kind(*kind));
            let rule = Rule {
                id: existing
                    .as_ref()
                    .filter(|rule| rule.source != RuleSource::Default)
                    .map_or_else(
                        || format!("rule-{}", ulid::Ulid::new()),
                        |rule| rule.id.clone(),
                    ),
                scope: scope.clone(),
                action: RuleAction::Kind(*kind),
                effect: *effect,
                label: rule_label(*kind, *effect, scope),
                source: RuleSource::Person,
                created_ms: now_ms(),
                expires_ms: None,
            };
            let undo = match existing {
                Some(old) if old.source != RuleSource::Default => Change::RestoreRule { rule: old },
                _ => Change::RemoveRule {
                    id: rule.id.clone(),
                },
            };
            handsoff
                .rules
                .upsert(rule)
                .await
                .map_err(|error| format!("Couldn't save the rule ({error})."))?;
            Ok(undo)
        }
        Change::RemoveRule { id } => {
            let rule = handsoff
                .rules
                .list()
                .await
                .into_iter()
                .find(|rule| rule.id == *id)
                .ok_or_else(|| format!("No rule {id}."))?;
            handsoff
                .rules
                .remove(id)
                .await
                .map_err(|error| format!("Couldn't remove the rule ({error})."))?;
            Ok(Change::RestoreRule { rule })
        }
        Change::RestoreRule { rule } => {
            handsoff
                .rules
                .upsert(rule.clone())
                .await
                .map_err(|error| format!("Couldn't save the rule ({error})."))?;
            Ok(Change::RemoveRule {
                id: rule.id.clone(),
            })
        }
        Change::SitePermission {
            site,
            permission,
            value,
        } => {
            let origin = origin_of(site).ok_or_else(|| format!("{site} isn't a site."))?;
            let browser = browser.ok_or("The browser is not connected.")?;
            browser
                .cdp(
                    "Browser.setPermission",
                    serde_json::json!({
                        "permission": {"name": permission},
                        "setting": value,
                        "origin": origin,
                    }),
                    None,
                )
                .await
                .map_err(|error| format!("The browser refused the change ({error})."))?;
            // The browser can't say what it was before, so undo returns the site to asking.
            Ok(Change::SitePermission {
                site: site.clone(),
                permission: permission.clone(),
                value: "prompt".into(),
            })
        }
    }
}

/// Records an approved, applied change for the person's history and undo.
pub async fn record(
    handsoff: &Handsoff,
    agent: &str,
    why: Option<String>,
    described: &Described,
    change: Change,
    undo: Change,
) -> ChangeRecord {
    let record = ChangeRecord {
        id: format!("change-{}", ulid::Ulid::new()),
        at_ms: now_ms(),
        agent: agent.to_string(),
        setting: described.setting.clone(),
        from: described.from.clone(),
        to: described.to.clone(),
        why,
        change,
        undo,
        undone: false,
    };
    handsoff.settings.push(record.clone()).await;
    record
}

/// The person's undo of an earlier change.
pub async fn undo(
    handsoff: &Handsoff,
    id: &str,
    browser: Option<&browseros_core::BrowserView>,
) -> Result<ChangeRecord, String> {
    let record = handsoff
        .settings
        .log()
        .await
        .into_iter()
        .find(|record| record.id == id && !record.undone)
        .ok_or_else(|| "That change was already undone, or isn't in the history.".to_string())?;
    apply(handsoff, &record.undo, browser).await?;
    handsoff
        .settings
        .mark_undone(id)
        .await
        .ok_or_else(|| "That change was already undone.".to_string())
}

/// Pages agents may not act on: Juno's own app (where approvals are given), any extension's
/// pages (password managers, wallets), and the browser's internal pages (settings, flags).
/// The person changes those; an agent asks with `juno_settings`.
#[must_use]
pub fn protected_page(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    [
        "chrome://",
        "chrome-extension://",
        "browseros://",
        "chrome-untrusted://",
        "devtools://",
        "edge://",
        "about:settings",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn juno_extension_and_browser_pages_are_protected() {
        for url in [
            "chrome-extension://pjimfkbpehlcllblajnpfamdfjhhlgkc/newtab.html#/inbox",
            "chrome://settings/passwords",
            "CHROME://extensions",
            "browseros://settings",
            "devtools://devtools/bundled/inspector.html",
        ] {
            assert!(protected_page(url), "{url}");
        }
        for url in [
            "https://careers.acme.com",
            "about:blank",
            "https://example.com/chrome://",
        ] {
            assert!(!protected_page(url), "{url}");
        }
    }

    #[test]
    fn changes_read_as_json_the_way_agents_write_them() {
        let change: Change = serde_json::from_value(serde_json::json!({
            "setting": "rule", "kind": "submit", "effect": "allow",
            "scope": {"type": "site", "site": "greenhouse.io"}
        }))
        .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(
            change,
            Change::Rule {
                kind: ActionKind::Submit,
                effect: Effect::Allow,
                scope: Scope::Site {
                    site: "greenhouse.io".into()
                }
            }
        );
        let limits: Change = serde_json::from_value(serde_json::json!({
            "setting": "spendingLimits", "perDay": 30000
        }))
        .unwrap_or_else(|error| panic!("{error}"));
        assert!(matches!(
            limits,
            Change::SpendingLimits {
                per_day: Some(30000),
                ..
            }
        ));
        assert_eq!(
            origin_of("maps.example.com").as_deref(),
            Some("https://maps.example.com")
        );
        assert_eq!(tokens(Some(2_000_000)), "2,000,000 tokens a day");
    }
}
