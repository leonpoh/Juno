//! The account registry and the sign-up guardrails (docs/handsoff/ACCOUNTS.md).
//!
//! Every account an agent creates for the person is planned here first: the registry checks the
//! sign-up caps (per day and per site), picks the login (an email alias where the person has set
//! one up, or "Sign in with Google/Apple"), and only after the person approves the sign-up card
//! does it record the account and let the gate pass the site's "Create account" button for that
//! session. Passwords are generated here and go straight into the browser's own password store;
//! the agent only ever sees "password saved".

use super::store::{JsonStore, now_ms, site_matches};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

const ACCOUNTS_FILE: &str = "accounts.json";
/// How long an approved sign-up lets the gate pass "Create account" on that site.
pub const SIGNUP_APPROVAL_MS: i64 = 30 * 60 * 1000;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountStatus {
    /// Approved by the person; the agent is filling in the sign-up form.
    Creating,
    Active,
    Unsubscribed,
    ClosureRequested,
    Closed,
    /// The sign-up never finished (declined at the site, or abandoned).
    Abandoned,
}

impl AccountStatus {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Creating => "Being created",
            Self::Active => "Active",
            Self::Unsubscribed => "Unsubscribed",
            Self::ClosureRequested => "Closure requested",
            Self::Closed => "Closed",
            Self::Abandoned => "Not finished",
        }
    }

    /// Accounts that still exist at the site and count towards the per-site cap.
    #[must_use]
    pub fn live(self) -> bool {
        matches!(
            self,
            Self::Creating | Self::Active | Self::Unsubscribed | Self::ClosureRequested
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginMethod {
    /// Email (usually an alias) and a generated password saved in the browser.
    Email,
    Google,
    Apple,
    Passkey,
}

/// Clean-up the person asked for from the registry; an agent picks these up as errands.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountRequest {
    Unsubscribe,
    CancelSubscription,
    DeleteAccount,
    RetireAlias,
}

impl AccountRequest {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Unsubscribe => "Unsubscribe from emails",
            Self::CancelSubscription => "Cancel subscription",
            Self::DeleteAccount => "Request account deletion",
            Self::RetireAlias => "Retire the email alias",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryNote {
    pub at_ms: i64,
    pub note: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub site: String,
    pub login: String,
    pub method: LoginMethod,
    pub created_ms: i64,
    /// The agent that created it; the person approved it.
    pub created_by: String,
    pub why: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<String>,
    /// Profile fields shared with the site at sign-up.
    #[serde(default)]
    pub shared: Vec<String>,
    /// The browser password store's credential id. Never the password itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_ref: Option<String>,
    pub status: AccountStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<AccountRequest>,
    #[serde(default)]
    pub history: Vec<HistoryNote>,
    /// The session whose sign-up approval is open (Creating only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_until_ms: Option<i64>,
}

/// Where sign-up email addresses come from.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "provider", rename_all = "snake_case")]
pub enum AliasSetting {
    /// Pick automatically: Gmail plus-addresses for a Gmail address, otherwise the email itself.
    #[default]
    Auto,
    /// `name+site@gmail.com`.
    GmailPlus { base: String },
    /// `site@domain`, for a person with a catch-all domain.
    Domain { domain: String },
    /// iCloud Hide My Email: the person makes one per site and pastes it in the Allow inbox.
    Icloud,
    /// Use the profile email unchanged.
    None,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Caps {
    pub per_day: u32,
    pub per_site: u32,
}

impl Default for Caps {
    fn default() -> Self {
        Self {
            per_day: 10,
            per_site: 1,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default)]
    pub caps: Caps,
    #[serde(default)]
    pub alias: AliasSetting,
    /// Sites where the person allows more than `caps.per_site` accounts, with their own limit.
    #[serde(default)]
    pub site_limits: std::collections::BTreeMap<String, u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Registry {
    #[serde(default)]
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub settings: Settings,
}

/// Why a sign-up cannot be planned right now.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refusal {
    /// The person already has a live account there: sign in instead.
    Exists {
        account: String,
        login: String,
    },
    /// Too many sign-ups today; resumes when the oldest one is a day old.
    DailyCap {
        cap: u32,
        resume_ms: i64,
    },
    SiteCap {
        cap: u32,
    },
}

impl Refusal {
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::Exists { login, .. } => format!(
                "The person already has an account here ({login}). Sign in with it: the browser's saved password fills through the credentials tool, or ask for a sign-in with juno_ask kind \"sign_in\". Do not create another."
            ),
            Self::DailyCap { cap, .. } => format!(
                "Sign-up limit reached: {cap} new accounts in the last 24 hours. Park this site and carry on with sites where the person already has an account."
            ),
            Self::SiteCap { cap } => format!(
                "The person allows {cap} account(s) on this site and has them. Sign in with the existing account."
            ),
        }
    }
}

pub struct Accounts {
    store: JsonStore,
    state: Mutex<Registry>,
}

/// A short, readable tag for a site in an alias: "boards.greenhouse.io" -> "greenhouse".
#[must_use]
pub fn site_tag(site: &str) -> String {
    let labels: Vec<&str> = site.split('.').filter(|label| !label.is_empty()).collect();
    let main = match labels.len() {
        0 => "site",
        1 => labels[0],
        n => {
            // Skip short second-level parts of country domains: "jobs.example.com.sg".
            let second = labels[n - 2];
            if n >= 3 && matches!(second, "com" | "co" | "org" | "net" | "gov" | "edu" | "ac") {
                labels[n - 3]
            } else {
                second
            }
        }
    };
    let tag: String = main
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if tag.is_empty() { "site".into() } else { tag }
}

/// The login to sign up with, or `None` when the person has to make the alias themselves
/// (iCloud Hide My Email) or has no email in their profile.
#[must_use]
pub fn alias_for(
    setting: &AliasSetting,
    profile_email: Option<&str>,
    site: &str,
) -> Option<String> {
    let tag = site_tag(site);
    let plus = |base: &str| -> Option<String> {
        let (local, domain) = base.trim().split_once('@')?;
        let local = local.split('+').next().unwrap_or(local);
        Some(format!("{local}+{tag}@{domain}"))
    };
    match setting {
        AliasSetting::Auto => {
            let email = profile_email?.trim();
            let domain = email.rsplit('@').next()?.to_ascii_lowercase();
            if matches!(domain.as_str(), "gmail.com" | "googlemail.com") {
                plus(email)
            } else {
                Some(email.to_string())
            }
        }
        AliasSetting::GmailPlus { base } => plus(base),
        AliasSetting::Domain { domain } => {
            Some(format!("{tag}@{}", domain.trim_start_matches('@')))
        }
        AliasSetting::Icloud => None,
        AliasSetting::None => profile_email.map(|email| email.trim().to_string()),
    }
}

/// A strong password from the system's randomness. It goes straight to the browser's password
/// store and is never returned to the agent.
pub fn generate_password() -> anyhow::Result<String> {
    use ring::rand::{SecureRandom, SystemRandom};
    const LOWER: &[u8] = b"abcdefghijkmnopqrstuvwxyz";
    const UPPER: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
    const DIGITS: &[u8] = b"23456789";
    const SYMBOLS: &[u8] = b"!#$%*+-=?@_";
    let all: Vec<u8> = [LOWER, UPPER, DIGITS, SYMBOLS].concat();
    let rng = SystemRandom::new();
    let mut bytes = [0u8; 24];
    rng.fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("no system randomness"))?;
    // One of each class first so every site's rules are met, then the rest from all classes.
    let mut chars: Vec<u8> = vec![
        LOWER[bytes[0] as usize % LOWER.len()],
        UPPER[bytes[1] as usize % UPPER.len()],
        DIGITS[bytes[2] as usize % DIGITS.len()],
        SYMBOLS[bytes[3] as usize % SYMBOLS.len()],
    ];
    chars.extend(bytes[4..20].iter().map(|b| all[*b as usize % all.len()]));
    // Shuffle so the classes are not in a fixed position.
    for i in (1..chars.len()).rev() {
        let j = bytes[20 + (i % 4)] as usize % (i + 1);
        chars.swap(i, j);
    }
    Ok(String::from_utf8(chars)?)
}

pub struct PlannedSignup {
    pub site: String,
    pub login: String,
    pub method: LoginMethod,
    pub why: String,
    pub shared: Vec<String>,
    pub agent: String,
    pub session: String,
    pub errand: Option<String>,
}

impl Accounts {
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let registry = store
            .load::<Registry>(ACCOUNTS_FILE)
            .ok()
            .flatten()
            .unwrap_or_default();
        Self {
            store,
            state: Mutex::new(registry),
        }
    }

    fn save(&self, registry: &Registry) {
        if let Err(error) = self.store.save(ACCOUNTS_FILE, registry) {
            tracing::warn!(%error, "could not save the account registry");
        }
    }

    pub async fn registry(&self) -> Registry {
        self.state.lock().await.clone()
    }

    pub async fn settings(&self) -> Settings {
        self.state.lock().await.settings.clone()
    }

    pub async fn set_settings(&self, settings: Settings) {
        let mut state = self.state.lock().await;
        state.settings = settings;
        self.save(&state);
    }

    pub async fn get(&self, id: &str) -> Option<Account> {
        self.state
            .lock()
            .await
            .accounts
            .iter()
            .find(|account| account.id == id)
            .cloned()
    }

    /// Live accounts on a site (or its subdomains).
    pub async fn for_site(&self, site: &str) -> Vec<Account> {
        self.state
            .lock()
            .await
            .accounts
            .iter()
            .filter(|account| account.status.live())
            .filter(|account| {
                site_matches(&account.site, site) || site_matches(site, &account.site)
            })
            .cloned()
            .collect()
    }

    /// Checks the guardrails before a sign-up card is shown.
    pub async fn check_caps(&self, site: &str, now: i64) -> Result<(), Refusal> {
        let state = self.state.lock().await;
        let on_site: Vec<&Account> = state
            .accounts
            .iter()
            .filter(|account| account.status.live())
            .filter(|account| {
                site_matches(&account.site, site) || site_matches(site, &account.site)
            })
            .collect();
        let site_cap = state
            .settings
            .site_limits
            .iter()
            .find(|(pattern, _)| site_matches(pattern, site))
            .map_or(state.settings.caps.per_site, |(_, limit)| *limit);
        if on_site.len() as u32 >= site_cap {
            if let Some(account) = on_site.first()
                && site_cap <= 1
            {
                return Err(Refusal::Exists {
                    account: account.id.clone(),
                    login: account.login.clone(),
                });
            }
            return Err(Refusal::SiteCap { cap: site_cap });
        }
        let mut today: Vec<i64> = state
            .accounts
            .iter()
            .filter(|account| account.status != AccountStatus::Abandoned)
            .map(|account| account.created_ms)
            .filter(|created| now - created < DAY_MS)
            .collect();
        today.sort_unstable();
        if today.len() as u32 >= state.settings.caps.per_day {
            return Err(Refusal::DailyCap {
                cap: state.settings.caps.per_day,
                resume_ms: today.first().copied().unwrap_or(now) + DAY_MS,
            });
        }
        Ok(())
    }

    /// Records an approved sign-up and opens its gate window for the session.
    pub async fn approve(&self, plan: PlannedSignup) -> Account {
        let now = now_ms();
        let mut state = self.state.lock().await;
        let account = Account {
            id: format!("account-{}", ulid::Ulid::new()),
            site: plan.site,
            login: plan.login,
            method: plan.method,
            created_ms: now,
            created_by: plan.agent,
            why: plan.why,
            errand: plan.errand,
            shared: plan.shared,
            password_ref: None,
            status: AccountStatus::Creating,
            request: None,
            history: vec![HistoryNote {
                at_ms: now,
                note: "Sign-up approved by the person".into(),
            }],
            approved_session: Some(plan.session),
            approved_until_ms: Some(now + SIGNUP_APPROVAL_MS),
        };
        state.accounts.push(account.clone());
        self.save(&state);
        account
    }

    /// Whether the gate may pass a "Create account" step for this session on this site,
    /// because the person approved the sign-up card.
    pub async fn signup_approved(&self, session: &str, site: &str, now: i64) -> Option<String> {
        self.state
            .lock()
            .await
            .accounts
            .iter()
            .find(|account| {
                account.status == AccountStatus::Creating
                    && account.approved_session.as_deref() == Some(session)
                    && account.approved_until_ms.is_some_and(|until| until > now)
                    && (site_matches(&account.site, site) || site_matches(site, &account.site))
            })
            .map(|account| account.id.clone())
    }

    pub async fn update(&self, id: &str, change: impl FnOnce(&mut Account)) -> Option<Account> {
        let mut state = self.state.lock().await;
        let account = state.accounts.iter_mut().find(|account| account.id == id)?;
        change(account);
        if !matches!(account.status, AccountStatus::Creating) {
            account.approved_session = None;
            account.approved_until_ms = None;
        }
        let account = account.clone();
        self.save(&state);
        Some(account)
    }

    /// Adds a note to an account's history.
    pub async fn note(&self, id: &str, note: impl Into<String>) -> Option<Account> {
        let note = note.into();
        self.update(id, |account| {
            account.history.push(HistoryNote {
                at_ms: now_ms(),
                note,
            });
        })
        .await
    }

    /// Clean-up the person asked for, oldest first.
    pub async fn requests(&self) -> Vec<Account> {
        self.state
            .lock()
            .await
            .accounts
            .iter()
            .filter(|account| account.request.is_some())
            .cloned()
            .collect()
    }
}


/// Device sync (`sync.rs`): the whole document out, and a merged one back in.
impl Accounts {
    pub(super) async fn sync_export(&self) -> serde_json::Value {
        serde_json::to_value(&*self.state.lock().await).unwrap_or_default()
    }

    pub(super) async fn sync_import(&self, value: serde_json::Value) -> anyhow::Result<()> {
        let next: Registry = serde_json::from_value(value)?;
        let mut state = self.state.lock().await;
        self.save(&next);
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(site: &str, session: &str) -> PlannedSignup {
        PlannedSignup {
            site: site.into(),
            login: "leon+greenhouse@gmail.com".into(),
            method: LoginMethod::Email,
            why: "Apply to Acme".into(),
            shared: vec!["fullName".into(), "email".into()],
            agent: "Claude".into(),
            session: session.into(),
            errand: None,
        }
    }

    #[test]
    fn aliases_follow_the_setting() {
        assert_eq!(site_tag("boards.greenhouse.io"), "greenhouse");
        assert_eq!(site_tag("careers.example.com.sg"), "example");
        assert_eq!(
            alias_for(
                &AliasSetting::Auto,
                Some("leon.p+x@gmail.com"),
                "jobs.lever.co"
            ),
            Some("leon.p+lever@gmail.com".into())
        );
        assert_eq!(
            alias_for(&AliasSetting::Auto, Some("me@work.sg"), "jobs.lever.co"),
            Some("me@work.sg".into())
        );
        assert_eq!(
            alias_for(
                &AliasSetting::Domain {
                    domain: "leon.dev".into()
                },
                None,
                "myworkdayjobs.com"
            ),
            Some("myworkdayjobs@leon.dev".into())
        );
        assert_eq!(
            alias_for(&AliasSetting::Icloud, Some("a@b.c"), "x.com"),
            None
        );
        assert_eq!(alias_for(&AliasSetting::Auto, None, "x.com"), None);
    }

    #[test]
    fn passwords_are_strong_and_differ() -> anyhow::Result<()> {
        let one = generate_password()?;
        let two = generate_password()?;
        assert_eq!(one.len(), 20);
        assert_ne!(one, two);
        assert!(one.chars().any(|c| c.is_ascii_lowercase()));
        assert!(one.chars().any(|c| c.is_ascii_uppercase()));
        assert!(one.chars().any(|c| c.is_ascii_digit()));
        assert!(one.chars().any(|c| !c.is_ascii_alphanumeric()));
        Ok(())
    }

    #[tokio::test]
    async fn caps_stop_a_second_account_and_too_many_a_day() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let accounts = Accounts::open(JsonStore::at(dir.path().to_path_buf()));
        let now = now_ms();
        assert_eq!(accounts.check_caps("greenhouse.io", now).await, Ok(()));
        let made = accounts.approve(plan("greenhouse.io", "s1")).await;
        match accounts.check_caps("boards.greenhouse.io", now).await {
            Err(Refusal::Exists { login, .. }) => assert_eq!(login, made.login),
            other => anyhow::bail!("expected exists, got {other:?}"),
        }
        let mut settings = accounts.settings().await;
        settings.caps.per_day = 2;
        accounts.set_settings(settings).await;
        accounts.approve(plan("lever.co", "s1")).await;
        assert!(matches!(
            accounts.check_caps("ashbyhq.com", now).await,
            Err(Refusal::DailyCap { cap: 2, .. })
        ));
        // Abandoned sign-ups free the site and do not count towards the day.
        accounts
            .update(&made.id, |account| {
                account.status = AccountStatus::Abandoned
            })
            .await;
        assert_eq!(accounts.check_caps("greenhouse.io", now).await, Ok(()));
        Ok(())
    }

    #[tokio::test]
    async fn approval_window_is_per_session_site_and_survives_restart() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let store = JsonStore::at(dir.path().to_path_buf());
        let accounts = Accounts::open(store.clone());
        let made = accounts.approve(plan("greenhouse.io", "s1")).await;
        let now = now_ms();
        let reopened = Accounts::open(store);
        assert_eq!(
            reopened
                .signup_approved("s1", "boards.greenhouse.io", now)
                .await,
            Some(made.id.clone())
        );
        assert_eq!(
            reopened.signup_approved("s2", "greenhouse.io", now).await,
            None
        );
        assert_eq!(reopened.signup_approved("s1", "lever.co", now).await, None);
        assert_eq!(
            reopened
                .signup_approved("s1", "greenhouse.io", now + SIGNUP_APPROVAL_MS + 1)
                .await,
            None
        );
        reopened
            .update(&made.id, |account| account.status = AccountStatus::Active)
            .await;
        assert_eq!(
            reopened.signup_approved("s1", "greenhouse.io", now).await,
            None
        );
        Ok(())
    }
}
