//! The person's local profile and answer bank, encrypted at rest.
//!
//! Agents never invent facts about the person: everything they fill comes from here. The profile
//! holds CV versions, work history, education, skills, right to work, notice period and links;
//! the answer bank holds answers to questions forms ask ("Willing to relocate?"), each asked once
//! through the Allow inbox and reused after.
//!
//! Each field has a data scope: share freely, share per site (first use on a site asks), always
//! ask, or never share. The `juno_profile` tool applies the scopes before anything reaches the
//! model.
//!
//! Storage: one AES-256-GCM sealed document, `handsoff/profile.enc`, with a random key in
//! `handsoff/profile.key` readable only by the person's account. Moving the key into the OS
//! keychain is a planned follow-up.

use super::store::{JsonStore, now_ms};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tokio::sync::Mutex;

const PROFILE_FILE: &str = "profile.enc";
const KEY_FILE: &str = "profile.key";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sharing {
    /// Any site may get it.
    Free,
    /// The first use on each site asks; the answer is remembered for that site.
    PerSite,
    /// Every use asks.
    Ask,
    /// Never leaves the computer.
    Never,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Job {
    pub company: String,
    pub title: String,
    pub start: String,
    pub end: String,
    pub location: String,
    pub summary: String,
    pub achievements: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Education {
    pub school: String,
    pub qualification: String,
    pub field: String,
    pub start: String,
    pub end: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CvVersion {
    pub name: String,
    /// Local file path of the CV, for uploads the person allowed.
    pub path: String,
    /// Plain text of the CV, for tailoring.
    pub text: String,
}

/// The profile. Simple fields are strings so a scope can name each one.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub fields: BTreeMap<String, String>,
    pub work_history: Vec<Job>,
    pub education: Vec<Education>,
    pub skills: Vec<String>,
    pub cvs: Vec<CvVersion>,
}

/// Fields every profile starts with, and their default scopes.
pub const STANDARD_FIELDS: [(&str, Sharing); 14] = [
    ("fullName", Sharing::Free),
    ("preferredName", Sharing::Free),
    ("email", Sharing::Free),
    ("phone", Sharing::PerSite),
    ("location", Sharing::Free),
    ("address", Sharing::Ask),
    ("linkedin", Sharing::Free),
    ("github", Sharing::Free),
    ("portfolio", Sharing::Free),
    ("rightToWork", Sharing::PerSite),
    ("noticePeriod", Sharing::PerSite),
    ("salaryExpectation", Sharing::Ask),
    ("dateOfBirth", Sharing::Never),
    ("nationalId", Sharing::Never),
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub question: String,
    pub answer: String,
    pub created_ms: i64,
    #[serde(default)]
    pub used: u32,
    #[serde(default = "default_sharing")]
    pub sharing: Sharing,
}

fn default_sharing() -> Sharing {
    Sharing::Free
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Vault {
    pub profile: Profile,
    /// Field name -> scope. Fields not listed use `Free` for history/skills and `Ask` otherwise.
    pub scopes: BTreeMap<String, Sharing>,
    /// Normalised question -> answer.
    pub answers: BTreeMap<String, Answer>,
    /// "field|site" pairs the person allowed for per-site fields.
    pub site_grants: Vec<String>,
    /// Where each field's value came from, when an agent saved it rather than the person.
    pub sources: BTreeMap<String, Source>,
    /// What agents saved lately, newest first, each with what it replaced so the person can undo it.
    pub recent: Vec<Learned>,
}

/// Where a saved value came from.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Source {
    /// Who saved it: the agent's name.
    pub agent: String,
    /// Where it was seen, in the agent's words ("your CV", "shop.com account page").
    pub from: String,
    pub site: Option<String>,
    pub at_ms: i64,
}

/// One thing an agent saved on its own, shown in "New in your vault" until the person keeps or
/// undoes it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Learned {
    pub id: String,
    /// The field name, or "skills" / "workHistory" / "education".
    pub field: String,
    pub label: String,
    /// What it reads as, for the card.
    pub value: String,
    /// The field's value before this, to undo to. `None`: it was empty.
    pub previous: Option<String>,
    pub source: Source,
}

/// What `learn` did with a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LearnOutcome {
    /// Saved; the id undoes it.
    Saved { id: String, replaced: bool },
    /// The vault already had exactly this.
    Known,
    /// Sensitive: not saved; the agent must ask the person.
    Sensitive,
    /// Looks like a password, code or card number: never saved.
    Secret,
}

/// A job or a school read from a CV.
#[derive(Clone, Debug)]
pub enum Entry {
    Job(Job),
    School(Education),
}

fn dates(start: &str, end: &str) -> String {
    match (start.trim(), end.trim()) {
        ("", "") => String::new(),
        (start, "") => format!(" ({start})"),
        (start, end) => format!(" ({start} to {end})"),
    }
}

/// Most entries "New in your vault" keeps.
const RECENT_LIMIT: usize = 50;

/// A camelCase key from a field name or label, matching a standard field case-insensitively:
/// "Home address" -> "homeAddress", "EMAIL" -> "email".
#[must_use]
pub fn field_key(name: &str) -> String {
    let name = name.trim();
    if !name.is_empty()
        && name.chars().all(char::is_alphanumeric)
        && name.chars().any(char::is_lowercase)
    {
        let mut chars = name.chars();
        let key: String = chars
            .next()
            .map(|c| c.to_lowercase().chain(chars).collect())
            .unwrap_or_default();
        let flat = key.to_lowercase();
        return STANDARD_FIELDS
            .iter()
            .map(|(field, _)| *field)
            .find(|field| field.to_lowercase() == flat)
            .map_or(key, str::to_string);
    }
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut key = String::new();
    for (i, word) in words.iter().enumerate() {
        if i == 0 {
            key.push_str(word);
        } else {
            let mut chars = word.chars();
            if let Some(first) = chars.next() {
                key.extend(first.to_uppercase());
                key.push_str(chars.as_str());
            }
        }
    }
    let flat = key.to_lowercase();
    STANDARD_FIELDS
        .iter()
        .map(|(field, _)| *field)
        .chain(["firstName", "lastName"])
        .find(|field| field.to_lowercase() == flat)
        .map_or(key, str::to_string)
}

/// Fields too sensitive to save without the person: identity numbers, money, health.
#[must_use]
pub fn is_sensitive(field: &str) -> bool {
    let flat = field.to_lowercase();
    [
        "dateofbirth",
        "birth",
        "dob",
        "nationalid",
        "passport",
        "nric",
        "ssn",
        "socialsecurity",
        "taxid",
        "taxnumber",
        "licence",
        "license",
        "bank",
        "iban",
        "routing",
        "sortcode",
        "accountnumber",
        "salary",
        "income",
        "health",
        "medical",
        "disability",
        "religion",
        "ethnicity",
        "gender",
        "sexual",
        "criminal",
    ]
    .iter()
    .any(|word| flat.contains(word))
}

/// Values that are secrets in any field: passwords, one-time codes, card numbers.
#[must_use]
pub fn looks_secret(field: &str, value: &str) -> bool {
    let flat = field.to_lowercase();
    if [
        "password", "passcode", "pin", "otp", "code", "cvv", "cvc", "card", "secret", "token",
    ]
    .iter()
    .any(|word| flat.contains(word))
    {
        return true;
    }
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    let mostly_digits = value
        .chars()
        .all(|c| c.is_ascii_digit() || c == ' ' || c == '-');
    mostly_digits && (13..=19).contains(&digits.len())
}

/// What `juno_profile get` may hand out for one field on one site.
#[derive(Clone, Debug, PartialEq)]
pub enum Release {
    Share(String),
    NeedsPermission,
    Withheld,
    Missing,
}

/// Plain words for a field name on a card.
#[must_use]
pub fn field_label(field: &str) -> String {
    match field {
        "fullName" => "full name".into(),
        "preferredName" => "preferred name".into(),
        "rightToWork" => "right-to-work status".into(),
        "noticePeriod" => "notice period".into(),
        "salaryExpectation" => "salary expectation".into(),
        "dateOfBirth" => "date of birth".into(),
        "nationalId" => "ID number".into(),
        "linkedin" => "LinkedIn".into(),
        "github" => "GitHub".into(),
        "workHistory" => "work history".into(),
        // Any other camelCase key reads as words: "homeAddress" -> "home address".
        other => {
            let mut label = String::new();
            for c in other.chars() {
                if c.is_uppercase() && !label.is_empty() {
                    label.push(' ');
                }
                label.extend(c.to_lowercase());
            }
            label
        }
    }
}

/// The label with a capital first letter, for the Vault page.
#[must_use]
pub fn field_title(field: &str) -> String {
    let label = field_label(field);
    let mut chars = label.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Lower-case words only, so "Are you willing to relocate?" and "willing to relocate" match.
#[must_use]
pub fn question_key(question: &str) -> String {
    const FILLER: [&str; 12] = [
        "are", "you", "do", "the", "a", "an", "to", "your", "is", "of", "please", "what",
    ];
    question
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .filter(|word| !FILLER.contains(word))
        .collect::<Vec<_>>()
        .join(" ")
}

fn words(text: &str) -> std::collections::BTreeSet<String> {
    question_key(text)
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

pub struct ProfileStore {
    store: JsonStore,
    key: Option<LessSafeKey>,
    vault: Mutex<Vault>,
}

pub(super) fn load_or_create_key(store: &JsonStore) -> anyhow::Result<LessSafeKey> {
    let bytes = match store.load_bytes(KEY_FILE)? {
        Some(bytes) if bytes.len() == 32 => bytes,
        _ => {
            let mut bytes = vec![0u8; 32];
            SystemRandom::new()
                .fill(&mut bytes)
                .map_err(|_| anyhow::anyhow!("no system randomness"))?;
            store.save_bytes(KEY_FILE, &bytes)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(
                    store.path(KEY_FILE),
                    std::fs::Permissions::from_mode(0o600),
                )?;
            }
            bytes
        }
    };
    let key = UnboundKey::new(&AES_256_GCM, &bytes).map_err(|_| anyhow::anyhow!("bad key"))?;
    Ok(LessSafeKey::new(key))
}

pub(super) fn seal(key: &LessSafeKey, plain: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| anyhow::anyhow!("no system randomness"))?;
    let mut data = plain.to_vec();
    key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut data)
        .map_err(|_| anyhow::anyhow!("could not encrypt"))?;
    let mut out = nonce.to_vec();
    out.extend(data);
    Ok(out)
}

pub(super) fn open(key: &LessSafeKey, sealed: &[u8]) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(sealed.len() > NONCE_LEN, "sealed file is too short");
    let (nonce, rest) = sealed.split_at(NONCE_LEN);
    let nonce =
        Nonce::try_assume_unique_for_key(nonce).map_err(|_| anyhow::anyhow!("bad nonce"))?;
    let mut data = rest.to_vec();
    let plain = key
        .open_in_place(nonce, Aad::empty(), &mut data)
        .map_err(|_| anyhow::anyhow!("sealed file could not be decrypted"))?;
    Ok(plain.to_vec())
}

impl ProfileStore {
    /// Opens the vault. If the key or file cannot be read, the vault starts empty in memory and
    /// refuses to save, so a broken key never overwrites the person's real profile.
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let key = match load_or_create_key(&store) {
            Ok(key) => Some(key),
            Err(error) => {
                tracing::warn!(%error, "profile key unavailable; profile is read-only and empty");
                None
            }
        };
        let vault = key
            .as_ref()
            .and_then(|key| {
                let sealed = store.load_bytes(PROFILE_FILE).ok()??;
                match open(key, &sealed).and_then(|plain| Ok(serde_json::from_slice(&plain)?)) {
                    Ok(vault) => Some(vault),
                    Err(error) => {
                        tracing::warn!(%error, "profile could not be read");
                        None
                    }
                }
            })
            .unwrap_or_else(|| {
                let mut vault = Vault::default();
                for (field, sharing) in STANDARD_FIELDS {
                    vault.scopes.insert(field.to_string(), sharing);
                }
                vault
            });
        Self {
            store,
            key,
            vault: Mutex::new(vault),
        }
    }

    fn persist(&self, vault: &Vault) -> anyhow::Result<()> {
        let key = self
            .key
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("profile key unavailable"))?;
        let sealed = seal(key, &serde_json::to_vec(vault)?)?;
        self.store.save_bytes(PROFILE_FILE, &sealed)
    }

    pub async fn vault(&self) -> Vault {
        self.vault.lock().await.clone()
    }

    pub async fn replace(&self, vault: Vault) -> anyhow::Result<()> {
        let mut current = self.vault.lock().await;
        self.persist(&vault)?;
        *current = vault;
        Ok(())
    }

    pub async fn update(&self, change: impl FnOnce(&mut Vault)) -> anyhow::Result<()> {
        let mut vault = self.vault.lock().await;
        let mut next = vault.clone();
        change(&mut next);
        self.persist(&next)?;
        *vault = next;
        Ok(())
    }

    /// An agent saves a fact about the person it came across. Plain facts save straight away and
    /// show in "New in your vault" with an undo; sensitive ones are refused (the agent asks the
    /// person instead) and secrets are never saved.
    pub async fn learn(
        &self,
        field: &str,
        value: &str,
        source: Source,
    ) -> anyhow::Result<LearnOutcome> {
        let value = value.trim();
        anyhow::ensure!(!value.is_empty(), "nothing to save");
        let key = field_key(field);
        anyhow::ensure!(!key.is_empty(), "no field name");
        if looks_secret(&key, value) {
            return Ok(LearnOutcome::Secret);
        }
        if is_sensitive(&key) {
            return Ok(LearnOutcome::Sensitive);
        }
        let mut outcome = LearnOutcome::Known;
        self.update(|vault| {
            let (previous, changed) = match key.as_str() {
                "skills" => {
                    let new: Vec<String> = value
                        .split([',', ';', '\n'])
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .filter(|s| {
                            !vault
                                .profile
                                .skills
                                .iter()
                                .any(|k| k.eq_ignore_ascii_case(s))
                        })
                        .map(str::to_string)
                        .collect();
                    let before = vault.profile.skills.join(", ");
                    let changed = !new.is_empty();
                    vault.profile.skills.extend(new);
                    (Some(before).filter(|b| !b.is_empty()), changed)
                }
                _ => {
                    let before = vault
                        .profile
                        .fields
                        .get(&key)
                        .cloned()
                        .filter(|v| !v.trim().is_empty());
                    let changed = before.as_deref() != Some(value);
                    if changed {
                        vault.profile.fields.insert(key.clone(), value.to_string());
                        // A field the person never set a scope for: ask once per site.
                        vault.scopes.entry(key.clone()).or_insert(Sharing::PerSite);
                    }
                    (before, changed)
                }
            };
            if !changed {
                return;
            }
            let id = format!("learned-{}-{}", now_ms(), vault.recent.len());
            vault.sources.insert(key.clone(), source.clone());
            vault.recent.insert(
                0,
                Learned {
                    id: id.clone(),
                    field: key.clone(),
                    label: field_title(&key),
                    value: value.to_string(),
                    previous: previous.clone(),
                    source: source.clone(),
                },
            );
            vault.recent.truncate(RECENT_LIMIT);
            outcome = LearnOutcome::Saved {
                id,
                replaced: previous.is_some(),
            };
        })
        .await?;
        Ok(outcome)
    }

    /// Saves a job or a school an agent read from the person's CV, unless it is already there.
    pub async fn learn_entry(&self, entry: Entry, source: Source) -> anyhow::Result<LearnOutcome> {
        let mut outcome = LearnOutcome::Known;
        self.update(|vault| {
            let (field, value) = match entry {
                Entry::Job(job) => {
                    let known = vault.profile.work_history.iter().any(|j| {
                        j.company.eq_ignore_ascii_case(&job.company)
                            && j.title.eq_ignore_ascii_case(&job.title)
                    });
                    if known || job.company.trim().is_empty() {
                        return;
                    }
                    let value = format!(
                        "{} at {}{}",
                        job.title,
                        job.company,
                        dates(&job.start, &job.end)
                    );
                    vault.profile.work_history.push(job);
                    ("workHistory", value)
                }
                Entry::School(school) => {
                    let known = vault.profile.education.iter().any(|e| {
                        e.school.eq_ignore_ascii_case(&school.school)
                            && e.qualification.eq_ignore_ascii_case(&school.qualification)
                    });
                    if known || school.school.trim().is_empty() {
                        return;
                    }
                    let value = format!(
                        "{}{}{}",
                        school.qualification,
                        if school.qualification.is_empty() {
                            ""
                        } else {
                            ", "
                        },
                        school.school
                    );
                    vault.profile.education.push(school);
                    ("education", value)
                }
            };
            let id = format!("learned-{}-{}", now_ms(), vault.recent.len());
            vault.recent.insert(
                0,
                Learned {
                    id: id.clone(),
                    field: field.to_string(),
                    label: field_title(field),
                    value,
                    previous: None,
                    source,
                },
            );
            vault.recent.truncate(RECENT_LIMIT);
            outcome = LearnOutcome::Saved {
                id,
                replaced: false,
            };
        })
        .await?;
        Ok(outcome)
    }

    /// Undoes one thing an agent saved: the field goes back to what it was. Returns whether it
    /// was found.
    pub async fn undo(&self, id: &str) -> anyhow::Result<bool> {
        let mut found = false;
        self.update(|vault| {
            let Some(at) = vault.recent.iter().position(|l| l.id == id) else {
                return;
            };
            found = true;
            let learned = vault.recent.remove(at);
            match learned.field.as_str() {
                "skills" => {
                    let added: Vec<String> = learned
                        .value
                        .split([',', ';', '\n'])
                        .map(|s| s.trim().to_lowercase())
                        .collect();
                    vault
                        .profile
                        .skills
                        .retain(|s| !added.contains(&s.to_lowercase()));
                }
                "workHistory" => {
                    if let Some(at) = vault.profile.work_history.iter().rposition(|j| {
                        learned
                            .value
                            .starts_with(&format!("{} at {}", j.title, j.company))
                    }) {
                        vault.profile.work_history.remove(at);
                    }
                }
                "education" => {
                    if let Some(at) = vault
                        .profile
                        .education
                        .iter()
                        .rposition(|e| learned.value.ends_with(&e.school))
                    {
                        vault.profile.education.remove(at);
                    }
                }
                field => {
                    match &learned.previous {
                        Some(previous) => {
                            vault
                                .profile
                                .fields
                                .insert(field.to_string(), previous.clone());
                        }
                        None => {
                            vault.profile.fields.remove(field);
                            // A detail the agent made up a name for goes away whole.
                            if !STANDARD_FIELDS
                                .iter()
                                .any(|(standard, _)| *standard == field)
                            {
                                vault.scopes.remove(field);
                            }
                        }
                    }
                    vault.sources.remove(field);
                }
            }
        })
        .await?;
        Ok(found)
    }

    /// The person is happy with what an agent saved: it leaves "New in your vault".
    pub async fn keep(&self, id: &str) -> anyhow::Result<bool> {
        let mut found = false;
        self.update(|vault| {
            let before = vault.recent.len();
            vault.recent.retain(|l| l.id != id);
            found = vault.recent.len() != before;
        })
        .await?;
        Ok(found)
    }

    /// Applies the field's scope for this site.
    pub async fn release(&self, field: &str, site: Option<&str>) -> Release {
        let vault = self.vault.lock().await;
        let Some(value) = vault
            .profile
            .fields
            .get(field)
            .filter(|v| !v.trim().is_empty())
        else {
            return Release::Missing;
        };
        match vault.scopes.get(field).copied().unwrap_or(Sharing::Ask) {
            Sharing::Free => Release::Share(value.clone()),
            Sharing::Never => Release::Withheld,
            Sharing::Ask => Release::NeedsPermission,
            Sharing::PerSite => {
                let granted =
                    site.is_some_and(|site| vault.site_grants.contains(&format!("{field}|{site}")));
                if granted {
                    Release::Share(value.clone())
                } else {
                    Release::NeedsPermission
                }
            }
        }
    }

    /// Records the person's "yes" for a field: remembered per site for per-site fields.
    pub async fn grant(&self, field: &str, site: &str) -> anyhow::Result<()> {
        let grant = format!("{field}|{site}");
        self.update(|vault| {
            if !vault.site_grants.contains(&grant) {
                vault.site_grants.push(grant);
            }
        })
        .await
    }

    /// The saved answer to a question, matched loosely on its words.
    pub async fn find_answer(&self, question: &str) -> Option<Answer> {
        let key = question_key(question);
        let mut vault = self.vault.lock().await;
        let found_key = if vault.answers.contains_key(&key) {
            Some(key)
        } else {
            // Loose match: most of the saved question's words appear in the new one, and vice versa.
            let asked = words(question);
            vault
                .answers
                .iter()
                .map(|(saved_key, answer)| {
                    let saved = words(&answer.question);
                    let shared = saved.intersection(&asked).count();
                    let score = shared as f64 / saved.len().max(asked.len()).max(1) as f64;
                    (saved_key.clone(), score)
                })
                .filter(|(_, score)| *score >= 0.75)
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(key, _)| key)
        }?;
        let answer = vault.answers.get_mut(&found_key)?;
        answer.used += 1;
        Some(answer.clone())
    }

    pub async fn save_answer(&self, question: &str, answer: &str) -> anyhow::Result<()> {
        let key = question_key(question);
        let answer = Answer {
            question: question.to_string(),
            answer: answer.to_string(),
            created_ms: now_ms(),
            used: 0,
            sharing: Sharing::Free,
        };
        self.update(|vault| {
            vault.answers.insert(key, answer);
        })
        .await
    }

    /// Read-back: which of these filled values are not backed by the profile or answer bank. An
    /// empty result means every value traces to something the person gave.
    pub async fn unbacked(&self, values: &[(String, String)]) -> Vec<(String, String)> {
        let vault = self.vault.lock().await;
        let mut known: Vec<String> = vault.profile.fields.values().cloned().collect();
        known.extend(vault.answers.values().map(|a| a.answer.clone()));
        known.extend(vault.profile.skills.iter().cloned());
        for job in &vault.profile.work_history {
            known.extend([
                job.company.clone(),
                job.title.clone(),
                job.start.clone(),
                job.end.clone(),
                job.location.clone(),
            ]);
        }
        for school in &vault.profile.education {
            known.extend([
                school.school.clone(),
                school.qualification.clone(),
                school.field.clone(),
                school.start.clone(),
                school.end.clone(),
            ]);
        }
        let normal = |text: &str| {
            text.to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        };
        let known: Vec<String> = known
            .iter()
            .map(|k| normal(k))
            .filter(|k| !k.is_empty())
            .collect();
        values
            .iter()
            .filter(|(_, value)| {
                let value = normal(value);
                !value.is_empty() && !known.iter().any(|k| k == &value)
            })
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, ProfileStore, JsonStore) {
        let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let json = JsonStore::at(dir.path().to_path_buf());
        (dir, ProfileStore::open(json.clone()), json)
    }

    #[tokio::test]
    async fn the_profile_is_encrypted_at_rest_and_reopens() -> anyhow::Result<()> {
        let (_dir, profile, json) = store();
        profile
            .update(|vault| {
                vault
                    .profile
                    .fields
                    .insert("fullName".into(), "Leon Example".into());
            })
            .await?;
        let raw = json.load_bytes(PROFILE_FILE)?.unwrap_or_default();
        assert!(!String::from_utf8_lossy(&raw).contains("Leon Example"));
        let reopened = ProfileStore::open(json);
        assert_eq!(
            reopened.release("fullName", None).await,
            Release::Share("Leon Example".into())
        );
        Ok(())
    }

    #[tokio::test]
    async fn scopes_decide_what_leaves_the_computer() -> anyhow::Result<()> {
        let (_dir, profile, _json) = store();
        profile
            .update(|vault| {
                vault
                    .profile
                    .fields
                    .insert("phone".into(), "+65 1234 5678".into());
                vault
                    .profile
                    .fields
                    .insert("nationalId".into(), "S1234567A".into());
            })
            .await?;
        assert_eq!(
            profile.release("phone", Some("grab.com")).await,
            Release::NeedsPermission
        );
        profile.grant("phone", "grab.com").await?;
        assert!(matches!(
            profile.release("phone", Some("grab.com")).await,
            Release::Share(_)
        ));
        assert_eq!(
            profile.release("phone", Some("other.com")).await,
            Release::NeedsPermission
        );
        assert_eq!(
            profile.release("nationalId", Some("grab.com")).await,
            Release::Withheld
        );
        assert_eq!(profile.release("github", None).await, Release::Missing);
        Ok(())
    }

    #[tokio::test]
    async fn questions_are_asked_once_and_matched_loosely() -> anyhow::Result<()> {
        let (_dir, profile, _json) = store();
        profile
            .save_answer("Are you willing to relocate?", "No")
            .await?;
        assert_eq!(
            profile
                .find_answer("Willing to relocate")
                .await
                .map(|a| a.answer),
            Some("No".into())
        );
        assert!(
            profile
                .find_answer("Do you have a driving licence?")
                .await
                .is_none()
        );
        Ok(())
    }

    #[tokio::test]
    async fn read_back_flags_values_not_in_the_profile() -> anyhow::Result<()> {
        let (_dir, profile, _json) = store();
        profile
            .update(|vault| {
                vault
                    .profile
                    .fields
                    .insert("email".into(), "leon@example.com".into());
                vault.profile.work_history.push(Job {
                    company: "Acme".into(),
                    title: "Analyst".into(),
                    ..Job::default()
                });
            })
            .await?;
        let unbacked = profile
            .unbacked(&[
                ("Email".into(), "Leon@Example.com".into()),
                ("Employer".into(), "Acme".into()),
                ("Years of experience".into(), "12".into()),
            ])
            .await;
        assert_eq!(
            unbacked,
            vec![("Years of experience".to_string(), "12".to_string())]
        );
        Ok(())
    }

    fn seen(from: &str) -> Source {
        Source {
            agent: "claude".into(),
            from: from.into(),
            site: None,
            at_ms: 1,
        }
    }

    #[test]
    fn field_names_become_keys_and_labels() {
        assert_eq!(field_key("EMAIL"), "email");
        assert_eq!(field_key("Full name"), "fullName");
        assert_eq!(field_key("Home address"), "homeAddress");
        assert_eq!(field_key("shirtSize"), "shirtSize");
        assert_eq!(field_title("homeAddress"), "Home address");
        assert_eq!(field_title("fullName"), "Full name");
        assert_eq!(field_title("linkedin"), "LinkedIn");
    }

    #[tokio::test]
    async fn agents_save_plain_facts_and_the_person_can_undo_them() -> anyhow::Result<()> {
        let (_dir, profile, json) = store();
        profile
            .update(|v| {
                v.profile.fields.insert("phone".into(), "1111".into());
            })
            .await?;
        let LearnOutcome::Saved { id, replaced } = profile
            .learn("Phone", "+65 9000 0000", seen("acme.com account page"))
            .await?
        else {
            anyhow::bail!("not saved");
        };
        assert!(replaced);
        let first = profile.learn("Shirt size", "M", seen("your CV")).await?;
        assert_eq!(
            profile.learn("shirtSize", "M", seen("your CV")).await?,
            LearnOutcome::Known
        );
        let vault = ProfileStore::open(json).vault().await;
        assert_eq!(vault.profile.fields["phone"], "+65 9000 0000");
        assert_eq!(vault.profile.fields["shirtSize"], "M");
        assert_eq!(vault.scopes["shirtSize"], Sharing::PerSite);
        assert_eq!(vault.sources["phone"].from, "acme.com account page");
        assert_eq!(vault.recent.len(), 2);
        assert!(profile.undo(&id).await?);
        assert_eq!(profile.vault().await.profile.fields["phone"], "1111");
        let LearnOutcome::Saved { id, .. } = first else {
            anyhow::bail!("not saved")
        };
        assert!(profile.keep(&id).await?);
        let vault = profile.vault().await;
        assert!(vault.recent.is_empty());
        assert_eq!(vault.profile.fields["shirtSize"], "M");
        let LearnOutcome::Saved { id, .. } =
            profile.learn("Locker number", "12", seen("x")).await?
        else {
            anyhow::bail!("not saved");
        };
        assert!(profile.undo(&id).await?);
        let vault = profile.vault().await;
        assert!(!vault.profile.fields.contains_key("lockerNumber"));
        assert!(!vault.scopes.contains_key("lockerNumber"));
        Ok(())
    }

    #[tokio::test]
    async fn sensitive_facts_and_secrets_are_not_saved() -> anyhow::Result<()> {
        let (_dir, profile, _json) = store();
        assert_eq!(
            profile
                .learn("passport number", "K1234567", seen("x"))
                .await?,
            LearnOutcome::Sensitive
        );
        assert_eq!(
            profile
                .learn("Date of birth", "1990-01-01", seen("x"))
                .await?,
            LearnOutcome::Sensitive
        );
        assert_eq!(
            profile.learn("password", "hunter2", seen("x")).await?,
            LearnOutcome::Secret
        );
        assert_eq!(
            profile
                .learn("note", "4242 4242 4242 4242", seen("x"))
                .await?,
            LearnOutcome::Secret
        );
        assert!(profile.vault().await.recent.is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn jobs_and_skills_from_a_cv_add_once_and_undo() -> anyhow::Result<()> {
        let (_dir, profile, _json) = store();
        let job = Job {
            company: "Acme".into(),
            title: "PM".into(),
            start: "2021".into(),
            ..Job::default()
        };
        let LearnOutcome::Saved { id, .. } = profile
            .learn_entry(Entry::Job(job.clone()), seen("your CV"))
            .await?
        else {
            anyhow::bail!("not saved");
        };
        assert_eq!(
            profile
                .learn_entry(Entry::Job(job), seen("your CV"))
                .await?,
            LearnOutcome::Known
        );
        profile
            .learn("skills", "SQL, Figma", seen("your CV"))
            .await?;
        profile
            .learn("skills", "sql, Python", seen("your CV"))
            .await?;
        let vault = profile.vault().await;
        assert_eq!(vault.profile.skills, vec!["SQL", "Figma", "Python"]);
        assert!(profile.undo(&id).await?);
        assert!(profile.vault().await.profile.work_history.is_empty());
        Ok(())
    }
}
