//! Standing rules: what agents may do without asking, must ask about, or may never do.
//!
//! Each rule pairs a scope (all sites, one site, one errand) with an action (one kind, or any)
//! and an effect. Rules persist in `handsoff/rules.json`, survive restarts, and are edited in the
//! cockpit's Permissions screen; remembered Allow-inbox choices land here too, so the ledger is
//! the one place every grant can be seen and revoked.
//!
//! Precedence: a `never` rule wins at any scope (an off-limits site stays off-limits whatever an
//! errand says). Otherwise the most specific scope wins (errand, then site, then all sites), and
//! among equally specific rules the stricter effect wins.

use super::{
    classify::ActionKind,
    store::{JsonStore, now_ms, site_matches},
};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

const RULES_FILE: &str = "rules.json";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Allow,
    Ask,
    Never,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Scope {
    All,
    /// One connected agent (an MCP client, by the name it reports). Sub-agents carry their
    /// parent's name as a prefix (`claude/researcher`), so a rule for the parent covers them too.
    Agent {
        agent: String,
    },
    Site {
        site: String,
    },
    Errand {
        errand: String,
    },
}

impl Scope {
    fn specificity(&self) -> u8 {
        match self {
            Self::All => 0,
            Self::Agent { .. } => 1,
            Self::Site { .. } => 2,
            Self::Errand { .. } => 3,
        }
    }

    fn covers(&self, at: &Where<'_>) -> bool {
        let Where {
            agent,
            site,
            errand,
        } = *at;
        match self {
            Self::All => true,
            Self::Agent { agent: name } => agent.is_some_and(|agent| agent_matches(name, agent)),
            Self::Site { site: pattern } => site.is_some_and(|site| site_matches(pattern, site)),
            Self::Errand { errand: id } => errand == Some(id.as_str()),
        }
    }
}

/// Where an action happens: which agent asks, on which site, for which errand.
#[derive(Clone, Copy, Debug, Default)]
pub struct Where<'a> {
    pub agent: Option<&'a str>,
    pub site: Option<&'a str>,
    pub errand: Option<&'a str>,
}

/// `claude` covers `claude` and its sub-agents `claude/…`; never a different agent that merely
/// shares a prefix (`claudette`).
#[must_use]
pub fn agent_matches(rule: &str, agent: &str) -> bool {
    let rule = rule.trim().to_ascii_lowercase();
    let agent = agent.trim().to_ascii_lowercase();
    agent == rule || agent.starts_with(&format!("{rule}/"))
}

/// Which actions a rule covers.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", untagged)]
pub enum RuleAction {
    Kind(ActionKind),
    Any(AnyAction),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnyAction {
    Any,
}

impl RuleAction {
    fn covers(self, kind: ActionKind) -> bool {
        match self {
            Self::Kind(rule) => rule == kind,
            Self::Any(_) => true,
        }
    }
}

/// Who made a rule: shipped defaults, the person in the Permissions screen, or a "remember"
/// choice in the Allow inbox.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleSource {
    Default,
    Person,
    Remembered,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    pub scope: Scope,
    pub action: RuleAction,
    pub effect: Effect,
    /// Plain words shown on the ledger and quoted when the rule refuses something.
    pub label: String,
    pub source: RuleSource,
    pub created_ms: i64,
    /// Time scopes: a grant that lapses on its own ("until 31 Jan", "until the errand ends").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_ms: Option<i64>,
}

impl Rule {
    fn live(&self, now: i64) -> bool {
        self.expires_ms.is_none_or(|expires| expires > now)
    }
}

/// What the rules say about one action.
#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    pub effect: Effect,
    pub rule: Option<Rule>,
}

/// The defaults from CONSENT.md for a new install.
#[must_use]
pub fn default_rules() -> Vec<Rule> {
    use ActionKind::*;
    let rule = |kind: ActionKind, effect: Effect| Rule {
        id: format!(
            "default-{}",
            serde_json::to_value(kind)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default()
        ),
        scope: Scope::All,
        action: RuleAction::Kind(kind),
        effect,
        label: format!(
            "{}: {}",
            kind.label(),
            match effect {
                Effect::Allow => "allowed",
                Effect::Ask => "ask me first",
                Effect::Never => "never",
            }
        ),
        source: RuleSource::Default,
        created_ms: 0,
        expires_ms: None,
    };
    vec![
        rule(Read, Effect::Allow),
        rule(Navigate, Effect::Allow),
        rule(Fill, Effect::Allow),
        rule(AddToCart, Effect::Allow),
        rule(Script, Effect::Allow),
        rule(CreateAccount, Effect::Ask),
        rule(Submit, Effect::Ask),
        rule(Pay, Effect::Ask),
        rule(ChangeAccount, Effect::Ask),
        rule(Delete, Effect::Ask),
        rule(ShareFile, Effect::Ask),
    ]
}

/// Pure precedence logic, separate from storage so it is easy to test.
#[must_use]
pub fn decide_with(rules: &[Rule], kind: ActionKind, at: Where<'_>, now: i64) -> Decision {
    let matching: Vec<&Rule> = rules
        .iter()
        .filter(|rule| rule.live(now) && rule.action.covers(kind) && rule.scope.covers(&at))
        .collect();
    if let Some(never) = matching.iter().find(|rule| rule.effect == Effect::Never) {
        return Decision {
            effect: Effect::Never,
            rule: Some((*never).clone()),
        };
    }
    let best = matching.into_iter().max_by(|a, b| {
        // Most specific scope first; a rule naming the exact kind beats an "any" rule; then the
        // stricter effect.
        let key = |rule: &Rule| {
            (
                rule.scope.specificity(),
                matches!(rule.action, RuleAction::Kind(_)),
                rule.effect,
            )
        };
        key(a).cmp(&key(b))
    });
    match best {
        Some(rule) => Decision {
            effect: rule.effect,
            rule: Some(rule.clone()),
        },
        // No rule at all: irreversible steps ask, everything else proceeds.
        None => Decision {
            effect: if kind.irreversible() {
                Effect::Ask
            } else {
                Effect::Allow
            },
            rule: None,
        },
    }
}

/// The persisted rule set.
pub struct RuleStore {
    store: JsonStore,
    rules: RwLock<Vec<Rule>>,
}

impl RuleStore {
    /// Loads saved rules, writing the defaults on first run. An unreadable file is reported and the
    /// defaults are used in memory without overwriting it.
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let rules = match store.load::<Vec<Rule>>(RULES_FILE) {
            Ok(Some(rules)) => rules,
            Ok(None) => {
                let defaults = default_rules();
                if let Err(error) = store.save(RULES_FILE, &defaults) {
                    tracing::warn!(%error, "could not write default hands-off rules");
                }
                defaults
            }
            Err(error) => {
                tracing::warn!(%error, "hands-off rules file is unreadable; using defaults in memory");
                default_rules()
            }
        };
        Self {
            store,
            rules: RwLock::new(rules),
        }
    }

    pub async fn list(&self) -> Vec<Rule> {
        self.rules.read().await.clone()
    }

    pub async fn decide(&self, kind: ActionKind, at: Where<'_>) -> Decision {
        decide_with(&self.rules.read().await, kind, at, now_ms())
    }

    /// Adds a rule, or replaces one with the same id.
    pub async fn upsert(&self, rule: Rule) -> anyhow::Result<()> {
        let mut rules = self.rules.write().await;
        rules.retain(|existing| existing.id != rule.id);
        rules.push(rule);
        self.store.save(RULES_FILE, &*rules)
    }

    /// Removes a rule. A default rule can be removed too: the person owns every rule, and with no
    /// rule left irreversible steps still ask.
    pub async fn remove(&self, id: &str) -> anyhow::Result<bool> {
        let mut rules = self.rules.write().await;
        let before = rules.len();
        rules.retain(|rule| rule.id != id);
        let removed = rules.len() != before;
        if removed {
            self.store.save(RULES_FILE, &*rules)?;
        }
        Ok(removed)
    }

    /// Drops every rule scoped to an errand, used when an errand ends so its grants expire with it.
    pub async fn end_errand(&self, errand: &str) -> anyhow::Result<()> {
        let mut rules = self.rules.write().await;
        rules.retain(|rule| !matches!(&rule.scope, Scope::Errand { errand: id } if id == errand));
        self.store.save(RULES_FILE, &*rules)
    }
}


/// Device sync (`sync.rs`): the whole document out, and a merged one back in.
impl RuleStore {
    pub(super) async fn sync_export(&self) -> serde_json::Value {
        serde_json::to_value(&*self.rules.read().await).unwrap_or_default()
    }

    pub(super) async fn sync_import(&self, value: serde_json::Value) -> anyhow::Result<()> {
        let next: Vec<Rule> = serde_json::from_value(value)?;
        let mut rules = self.rules.write().await;
        self.store.save(RULES_FILE, &next)?;
        *rules = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at<'a>(agent: Option<&'a str>, site: Option<&'a str>, errand: Option<&'a str>) -> Where<'a> {
        Where {
            agent,
            site,
            errand,
        }
    }

    fn person(scope: Scope, action: RuleAction, effect: Effect) -> Rule {
        Rule {
            id: ulid::Ulid::new().to_string(),
            scope,
            action,
            effect,
            label: "test".into(),
            source: RuleSource::Person,
            created_ms: 1,
            expires_ms: None,
        }
    }

    #[test]
    fn defaults_match_the_consent_spec() {
        let rules = default_rules();
        let effect = |kind| decide_with(&rules, kind, at(None, Some("x.com"), None), 10).effect;
        assert_eq!(effect(ActionKind::Read), Effect::Allow);
        assert_eq!(effect(ActionKind::Fill), Effect::Allow);
        assert_eq!(effect(ActionKind::AddToCart), Effect::Allow);
        assert_eq!(effect(ActionKind::Submit), Effect::Ask);
        assert_eq!(effect(ActionKind::Pay), Effect::Ask);
        assert_eq!(effect(ActionKind::CreateAccount), Effect::Ask);
        assert_eq!(effect(ActionKind::Delete), Effect::Ask);
    }

    #[test]
    fn never_wins_at_any_scope_and_specific_scopes_win_otherwise() {
        let mut rules = default_rules();
        rules.push(person(
            Scope::Site {
                site: "mybank.com".into(),
            },
            RuleAction::Any(AnyAction::Any),
            Effect::Never,
        ));
        rules.push(person(
            Scope::Errand {
                errand: "e1".into(),
            },
            RuleAction::Any(AnyAction::Any),
            Effect::Allow,
        ));
        rules.push(person(
            Scope::Site {
                site: "greenhouse.io".into(),
            },
            RuleAction::Kind(ActionKind::Submit),
            Effect::Allow,
        ));
        let bank = decide_with(
            &rules,
            ActionKind::Read,
            at(None, Some("login.mybank.com"), Some("e1")),
            10,
        );
        assert_eq!(bank.effect, Effect::Never);
        let errand = decide_with(
            &rules,
            ActionKind::Pay,
            at(None, Some("shop.com"), Some("e1")),
            10,
        );
        assert_eq!(errand.effect, Effect::Allow);
        let site = decide_with(
            &rules,
            ActionKind::Submit,
            at(None, Some("boards.greenhouse.io"), None),
            10,
        );
        assert_eq!(site.effect, Effect::Allow);
        let other = decide_with(
            &rules,
            ActionKind::Submit,
            at(None, Some("lever.co"), None),
            10,
        );
        assert_eq!(other.effect, Effect::Ask);
    }

    #[test]
    fn expired_grants_lapse_and_no_rules_still_ask_for_irreversible_steps() {
        let mut grant = person(
            Scope::All,
            RuleAction::Kind(ActionKind::Submit),
            Effect::Allow,
        );
        grant.expires_ms = Some(5);
        assert_eq!(
            decide_with(&[grant.clone()], ActionKind::Submit, Where::default(), 4).effect,
            Effect::Allow
        );
        assert_eq!(
            decide_with(&[grant], ActionKind::Submit, Where::default(), 6).effect,
            Effect::Ask
        );
        assert_eq!(
            decide_with(&[], ActionKind::Fill, Where::default(), 6).effect,
            Effect::Allow
        );
    }

    #[test]
    fn agent_rules_cover_sub_agents_and_sit_between_everyone_and_sites() {
        let mut rules = default_rules();
        rules.push(person(
            Scope::Agent {
                agent: "claude".into(),
            },
            RuleAction::Kind(ActionKind::Submit),
            Effect::Allow,
        ));
        rules.push(person(
            Scope::Agent {
                agent: "scraper".into(),
            },
            RuleAction::Any(AnyAction::Any),
            Effect::Never,
        ));
        rules.push(person(
            Scope::Site {
                site: "lever.co".into(),
            },
            RuleAction::Kind(ActionKind::Submit),
            Effect::Ask,
        ));
        let submit = |agent, site| {
            decide_with(
                &rules,
                ActionKind::Submit,
                at(Some(agent), Some(site), None),
                10,
            )
            .effect
        };
        assert_eq!(submit("claude", "greenhouse.io"), Effect::Allow);
        assert_eq!(submit("Claude/researcher", "greenhouse.io"), Effect::Allow);
        assert_eq!(submit("claudette", "greenhouse.io"), Effect::Ask);
        // A site rule is more specific than an agent rule.
        assert_eq!(submit("claude", "jobs.lever.co"), Effect::Ask);
        // A paused-for-good agent is refused everywhere, even for reading.
        assert_eq!(
            decide_with(
                &rules,
                ActionKind::Read,
                at(Some("scraper/x"), Some("a.com"), None),
                10
            )
            .effect,
            Effect::Never
        );
    }

    #[tokio::test]
    async fn rules_persist_across_restarts() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let store = JsonStore::at(dir.path().to_path_buf());
        let rules = RuleStore::open(store.clone());
        rules
            .upsert(person(
                Scope::Site {
                    site: "bank.com".into(),
                },
                RuleAction::Any(AnyAction::Any),
                Effect::Never,
            ))
            .await?;
        let reopened = RuleStore::open(store);
        assert_eq!(reopened.list().await.len(), default_rules().len() + 1);
        assert_eq!(
            reopened
                .decide(ActionKind::Read, at(None, Some("bank.com"), None))
                .await
                .effect,
            Effect::Never
        );
        Ok(())
    }
}
