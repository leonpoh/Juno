//! The job pipeline: shortlist, drafts, review and the submitted copy (features.md, "Jobs").
//!
//! ```text
//!  agent: juno_jobs shortlist ─► Proposed (fit, reasons, scam flags, aggregator note)
//!            person approves the shortlist (Allow inbox or Jobs screen) ─► Shortlisted / Skipped
//!  agent: draft (tailored CV, cover note, answers marked profile / answer bank / drafted)
//!            ─► Ready for review ─► person approves the review card ─► Approved
//!               (opens a gate window: that session may press Submit on that job's site once)
//!  agent: submitted (confirmation, exact answers and files) ─► Submitted, copy kept as proof
//!  person or agent: interview / closed
//! ```
//!
//! Quality over volume: pacing caps how many applications go out a day and how many are open
//! with one employer, and applying only starts from a shortlist the person approved. Everything
//! here holds personal data (CVs, answers), so it is sealed with the same local key as the
//! profile.

use super::{
    accounts::HistoryNote,
    allow::LabelledValue,
    mission::normalise_key,
    profile::{load_or_create_key, open, seal},
    store::{JsonStore, now_ms, site_matches, site_of},
};
use ring::aead::LessSafeKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tokio::sync::Mutex;

const JOBS_FILE: &str = "jobs.enc";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// How long an approved review card lets the gate pass that job's Submit for the session.
pub const SUBMIT_APPROVAL_MS: i64 = 60 * 60 * 1000;
const DESCRIPTION_LIMIT: usize = 20_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// On a proposed shortlist, waiting for the person.
    Proposed,
    Shortlisted,
    Skipped,
    Drafting,
    ReadyForReview,
    /// The person approved the review card; the agent may submit.
    Approved,
    Submitted,
    Interview,
    Closed,
}

impl Stage {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Proposed => "Waiting for your OK",
            Self::Shortlisted => "Shortlisted",
            Self::Skipped => "Skipped",
            Self::Drafting => "Drafting",
            Self::ReadyForReview => "Ready for your review",
            Self::Approved => "Approved, submitting",
            Self::Submitted => "Submitted",
            Self::Interview => "Interview",
            Self::Closed => "Closed",
        }
    }

    /// Applications still in flight with the employer, for the per-employer cap.
    #[must_use]
    pub fn open_with_employer(self) -> bool {
        matches!(
            self,
            Self::Drafting
                | Self::ReadyForReview
                | Self::Approved
                | Self::Submitted
                | Self::Interview
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswerSource {
    /// A fact from the person's profile.
    Profile,
    /// A saved answer the person gave before.
    AnswerBank,
    /// Written by the agent for this role; the person should read it.
    Drafted,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftAnswer {
    pub question: String,
    pub answer: String,
    pub source: AnswerSource,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    /// The tailored CV as text (or a note naming the CV version used).
    #[serde(default)]
    pub cv: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cv_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_note: Option<String>,
    #[serde(default)]
    pub answers: Vec<DraftAnswer>,
    #[serde(default)]
    pub updated_ms: i64,
}

/// Exactly what went to the employer, kept locally as proof.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmittedCopy {
    pub at_ms: i64,
    #[serde(default)]
    pub confirmation: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    pub draft: Draft,
    /// Values as they were on the page when submitted, if the agent read them back.
    #[serde(default)]
    pub page_values: Vec<LabelledValue>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub key: String,
    pub company: String,
    pub title: String,
    #[serde(default)]
    pub location: String,
    pub url: String,
    pub site: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub description: String,
    /// 0 to 100, the agent's fit estimate against the person's profile and targets.
    pub fit: u8,
    #[serde(default)]
    pub reasons: Vec<String>,
    #[serde(default)]
    pub concerns: Vec<String>,
    /// Scam-check findings; any flag keeps sensitive fields from being shared until the person OKs.
    #[serde(default)]
    pub flags: Vec<String>,
    /// Found on a job board rather than the employer's own careers page.
    #[serde(default)]
    pub aggregator: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub salary: Option<String>,
    pub stage: Stage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<String>,
    pub agent: String,
    pub session: String,
    pub created_ms: i64,
    pub updated_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub submitted: Option<SubmittedCopy>,
    #[serde(default)]
    pub history: Vec<HistoryNote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_until_ms: Option<i64>,
    /// The Allow item for this job's shortlist or review card, while one is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
}

impl Job {
    pub fn note(&mut self, note: impl Into<String>) {
        let now = now_ms();
        self.updated_ms = now;
        self.history.push(HistoryNote {
            at_ms: now,
            note: note.into(),
        });
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pacing {
    /// Applications submitted per rolling day.
    pub per_day: u32,
    /// Applications open with one employer at once.
    pub per_employer: u32,
}

impl Default for Pacing {
    fn default() -> Self {
        Self {
            per_day: 10,
            per_employer: 2,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pipeline {
    #[serde(default)]
    pub jobs: BTreeMap<String, Job>,
    #[serde(default)]
    pub pacing: Pacing,
}

/// A role an agent proposes for the shortlist.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub company: String,
    pub title: String,
    #[serde(default)]
    pub location: String,
    pub url: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub fit: u8,
    #[serde(default)]
    pub reasons: Vec<String>,
    #[serde(default)]
    pub concerns: Vec<String>,
    #[serde(default)]
    pub salary: Option<String>,
    /// How the posting asks to be contacted or applied to, if not through the page.
    #[serde(default)]
    pub contact: Option<String>,
}

const AGGREGATORS: [&str; 9] = [
    "linkedin.com",
    "indeed.com",
    "glassdoor.com",
    "jobstreet.com",
    "jobsdb.com",
    "monster.com",
    "ziprecruiter.com",
    "jooble.org",
    "careerbuilder.com",
];

#[must_use]
pub fn is_aggregator(site: &str) -> bool {
    AGGREGATORS.iter().any(|host| site_matches(host, site))
}

/// Red flags of fake postings, checked before anything sensitive is shared. Deliberately simple
/// and explainable: each flag is a sentence the person can judge.
#[must_use]
pub fn scam_flags(proposal: &Proposal) -> Vec<String> {
    let text = format!(
        "{} {} {} {}",
        proposal.title,
        proposal.description,
        proposal.contact.clone().unwrap_or_default(),
        proposal.salary.clone().unwrap_or_default()
    )
    .to_lowercase();
    let mut flags = Vec::new();
    let has = |needles: &[&str]| needles.iter().any(|needle| text.contains(needle));
    if has(&[
        "registration fee",
        "training fee",
        "pay for your",
        "upfront payment",
        "deposit",
        "buy equipment",
        "processing fee",
    ]) {
        flags.push("Asks you to pay money".to_string());
    }
    if has(&["telegram", "whatsapp", "wechat", "signal app"]) {
        flags.push("Moves the conversation to a chat app".to_string());
    }
    if has(&[
        "bank account",
        "nric",
        "passport number",
        "social security",
        "credit card",
    ]) {
        flags.push("Asks for bank or ID details up front".to_string());
    }
    if has(&[
        "no experience needed",
        "earn $",
        "earn up to",
        "work from home and earn",
        "daily pay",
        "commission only",
    ]) {
        flags.push("Promises easy money".to_string());
    }
    if has(&["crypto", "usdt", "gift card"]) {
        flags.push("Mentions crypto or gift cards".to_string());
    }
    if let Some(contact) = &proposal.contact {
        let contact = contact.to_lowercase();
        if ["@gmail.com", "@yahoo.", "@hotmail.", "@outlook.com"]
            .iter()
            .any(|free| contact.contains(free))
        {
            flags.push("Recruiter uses a free email address".to_string());
        }
    }
    if proposal.description.trim().len() < 200 {
        flags.push("Very short job description".to_string());
    }
    flags
}

/// The pipeline key for a role: one job found on two sites is one entry.
#[must_use]
pub fn job_key(company: &str, title: &str, location: &str) -> String {
    normalise_key(&format!("{company} | {title} | {location}"))
}

/// Why an application can't go out now.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PaceRefusal {
    Daily { cap: u32, resume_ms: i64 },
    Employer { cap: u32, company: String },
}

impl PaceRefusal {
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::Daily { cap, .. } => format!(
                "Today's limit of {cap} applications is reached. Keep drafting; submit tomorrow."
            ),
            Self::Employer { cap, company } => format!(
                "The person keeps at most {cap} applications open with {company}. Pick the best fit there and skip the rest."
            ),
        }
    }
}

pub struct Jobs {
    store: JsonStore,
    key: Option<LessSafeKey>,
    state: Mutex<Pipeline>,
}

impl Jobs {
    /// Opens the sealed pipeline. A key or file that can't be read starts empty and never saves,
    /// so it can't overwrite the person's real pipeline.
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let key = load_or_create_key(&store).ok();
        let pipeline = key
            .as_ref()
            .and_then(|key| {
                let sealed = store.load_bytes(JOBS_FILE).ok()??;
                open(key, &sealed)
                    .ok()
                    .and_then(|plain| serde_json::from_slice(&plain).ok())
            })
            .unwrap_or_default();
        Self {
            store,
            key,
            state: Mutex::new(pipeline),
        }
    }

    fn save(&self, pipeline: &Pipeline) {
        let Some(key) = &self.key else {
            tracing::warn!("jobs key unavailable; pipeline not saved");
            return;
        };
        let result = serde_json::to_vec(pipeline)
            .map_err(anyhow::Error::from)
            .and_then(|plain| seal(key, &plain))
            .and_then(|sealed| self.store.save_bytes(JOBS_FILE, &sealed));
        if let Err(error) = result {
            tracing::warn!(%error, "could not save the job pipeline");
        }
    }

    pub async fn pipeline(&self) -> Pipeline {
        self.state.lock().await.clone()
    }

    pub async fn get(&self, key: &str) -> Option<Job> {
        self.state.lock().await.jobs.get(key).cloned()
    }

    pub async fn set_pacing(&self, pacing: Pacing) {
        let mut state = self.state.lock().await;
        state.pacing = pacing;
        self.save(&state);
    }

    /// Adds proposed roles. Roles already in the pipeline are returned as duplicates, not added.
    pub async fn propose(
        &self,
        proposals: Vec<Proposal>,
        agent: &str,
        session: &str,
        errand: Option<String>,
    ) -> (Vec<Job>, Vec<String>) {
        let mut state = self.state.lock().await;
        let now = now_ms();
        let mut added = Vec::new();
        let mut duplicates = Vec::new();
        for proposal in proposals {
            let key = job_key(&proposal.company, &proposal.title, &proposal.location);
            if state.jobs.contains_key(&key) || added.iter().any(|job: &Job| job.key == key) {
                duplicates.push(key);
                continue;
            }
            let site = site_of(&proposal.url).unwrap_or_default();
            let flags = scam_flags(&proposal);
            let mut description = proposal.description.clone();
            if description.len() > DESCRIPTION_LIMIT {
                let mut cut = DESCRIPTION_LIMIT;
                while !description.is_char_boundary(cut) {
                    cut -= 1;
                }
                description.truncate(cut);
            }
            let mut job = Job {
                key: key.clone(),
                company: proposal.company,
                title: proposal.title,
                location: proposal.location,
                aggregator: is_aggregator(&site),
                url: proposal.url,
                site,
                source: proposal.source,
                description,
                fit: proposal.fit.min(100),
                reasons: proposal.reasons,
                concerns: proposal.concerns,
                flags,
                salary: proposal.salary,
                stage: Stage::Proposed,
                errand: errand.clone(),
                agent: agent.to_string(),
                session: session.to_string(),
                created_ms: now,
                updated_ms: now,
                draft: None,
                submitted: None,
                history: Vec::new(),
                approved_until_ms: None,
                item: None,
            };
            job.note(format!("Proposed by {agent}"));
            added.push(job);
        }
        added.sort_by_key(|job| std::cmp::Reverse(job.fit));
        for job in &added {
            state.jobs.insert(job.key.clone(), job.clone());
        }
        self.save(&state);
        (added, duplicates)
    }

    pub async fn update(&self, key: &str, change: impl FnOnce(&mut Job)) -> Option<Job> {
        let mut state = self.state.lock().await;
        let job = state.jobs.get_mut(key)?;
        change(job);
        job.updated_ms = now_ms();
        if job.stage != Stage::Approved {
            job.approved_until_ms = None;
        }
        let job = job.clone();
        self.save(&state);
        Some(job)
    }

    /// Moves a job to a stage with a note in its history.
    pub async fn move_to(&self, key: &str, stage: Stage, note: impl Into<String>) -> Option<Job> {
        let note = note.into();
        self.update(key, |job| {
            job.stage = stage;
            if stage == Stage::Approved {
                job.approved_until_ms = Some(now_ms() + SUBMIT_APPROVAL_MS);
            }
            job.note(note);
        })
        .await
    }

    /// Checks pacing before a job is drafted for submission.
    pub async fn check_pace(&self, key: &str, now: i64) -> Result<(), PaceRefusal> {
        let state = self.state.lock().await;
        let Some(job) = state.jobs.get(key) else {
            return Ok(());
        };
        let company = normalise_key(&job.company);
        let open = state
            .jobs
            .values()
            .filter(|other| other.key != job.key)
            .filter(|other| normalise_key(&other.company) == company)
            .filter(|other| other.stage.open_with_employer())
            .count() as u32;
        if open >= state.pacing.per_employer {
            return Err(PaceRefusal::Employer {
                cap: state.pacing.per_employer,
                company: job.company.clone(),
            });
        }
        let mut today: Vec<i64> = state
            .jobs
            .values()
            .filter_map(|job| job.submitted.as_ref().map(|copy| copy.at_ms))
            .filter(|at| now - at < DAY_MS)
            .collect();
        today.sort_unstable();
        if today.len() as u32 >= state.pacing.per_day {
            return Err(PaceRefusal::Daily {
                cap: state.pacing.per_day,
                resume_ms: today.first().copied().unwrap_or(now) + DAY_MS,
            });
        }
        Ok(())
    }

    /// Whether the gate may pass a Submit on this site for this session, because the person
    /// approved that application's review card.
    pub async fn submit_approved(&self, session: &str, site: &str, now: i64) -> Option<String> {
        self.state
            .lock()
            .await
            .jobs
            .values()
            .find(|job| {
                job.stage == Stage::Approved
                    && job.session == session
                    && job.approved_until_ms.is_some_and(|until| until > now)
                    && (site_matches(&job.site, site) || site_matches(site, &job.site))
            })
            .map(|job| job.key.clone())
    }

    /// Moves an agent's jobs from its old sessions to a new one, after it resumes an errand.
    pub async fn move_sessions(&self, old: &[String], session: &str) {
        let mut state = self.state.lock().await;
        let mut moved = false;
        for job in state.jobs.values_mut() {
            if old.contains(&job.session) {
                job.session = session.to_string();
                moved = true;
            }
        }
        if moved {
            self.save(&state);
        }
    }

    /// Jobs in one errand, for an agent picking it back up.
    pub async fn in_errand(&self, errand: &str) -> Vec<Job> {
        self.state
            .lock()
            .await
            .jobs
            .values()
            .filter(|job| job.errand.as_deref() == Some(errand))
            .cloned()
            .collect()
    }

    /// The job an Allow item belongs to, so deciding the item moves the job.
    pub async fn by_item(&self, item: &str) -> Vec<String> {
        self.state
            .lock()
            .await
            .jobs
            .values()
            .filter(|job| job.item.as_deref() == Some(item))
            .map(|job| job.key.clone())
            .collect()
    }
}


/// Device sync (`sync.rs`): the whole document out, and a merged one back in.
impl Jobs {
    pub(super) async fn sync_export(&self) -> serde_json::Value {
        serde_json::to_value(&*self.state.lock().await).unwrap_or_default()
    }

    pub(super) async fn sync_import(&self, value: serde_json::Value) -> anyhow::Result<()> {
        anyhow::ensure!(self.key.is_some(), "jobs key unavailable");
        let next: Pipeline = serde_json::from_value(value)?;
        let mut state = self.state.lock().await;
        self.save(&next);
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proposal(company: &str, title: &str, fit: u8) -> Proposal {
        Proposal {
            company: company.into(),
            title: title.into(),
            location: "Singapore".into(),
            url: format!("https://boards.greenhouse.io/{company}/jobs/1"),
            description: "We are hiring a product manager to own our payments roadmap. ".repeat(5),
            fit,
            reasons: vec!["Payments experience".into()],
            ..Proposal::default()
        }
    }

    #[test]
    fn scam_check_names_each_red_flag() {
        let fake = Proposal {
            title: "Remote data entry, no experience needed".into(),
            description: "Earn $500 daily pay. Pay a small registration fee, then message us on Telegram with your bank account.".into(),
            contact: Some("hr.jobs@gmail.com".into()),
            url: "https://example.com".into(),
            ..Proposal::default()
        };
        let flags = scam_flags(&fake);
        for expected in [
            "Asks you to pay money",
            "Moves the conversation to a chat app",
            "Asks for bank or ID details up front",
            "Promises easy money",
            "Recruiter uses a free email address",
            "Very short job description",
        ] {
            assert!(
                flags.iter().any(|flag| flag == expected),
                "missing {expected}: {flags:?}"
            );
        }
        assert!(scam_flags(&proposal("acme", "Product Manager", 80)).is_empty());
    }

    #[tokio::test]
    async fn proposals_dedupe_sort_by_fit_and_survive_restart_sealed() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let store = JsonStore::at(dir.path().to_path_buf());
        let jobs = Jobs::open(store.clone());
        let (added, duplicates) = jobs
            .propose(
                vec![
                    proposal("Acme", "Product Manager", 60),
                    proposal("Grab", "Senior PM", 90),
                    proposal("acme", "Product  Manager", 70),
                ],
                "Claude",
                "s1",
                None,
            )
            .await;
        assert_eq!(
            added.iter().map(|job| job.fit).collect::<Vec<_>>(),
            [90, 60]
        );
        assert_eq!(duplicates.len(), 1);
        let raw = std::fs::read(dir.path().join(JOBS_FILE))?;
        assert!(
            !String::from_utf8_lossy(&raw).contains("Grab"),
            "pipeline must be sealed"
        );
        let reopened = Jobs::open(store);
        assert_eq!(reopened.pipeline().await.jobs.len(), 2);
        let mut linkedin = proposal("Shopee", "PM", 50);
        linkedin.url = "https://www.linkedin.com/jobs/view/1".into();
        let (added, _) = reopened.propose(vec![linkedin], "Claude", "s1", None).await;
        assert!(added[0].aggregator);
        Ok(())
    }

    #[tokio::test]
    async fn pacing_and_the_submit_window() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let jobs = Jobs::open(JsonStore::at(dir.path().to_path_buf()));
        jobs.set_pacing(Pacing {
            per_day: 1,
            per_employer: 1,
        })
        .await;
        let (added, _) = jobs
            .propose(
                vec![
                    proposal("Acme", "PM", 80),
                    proposal("Acme", "Senior PM", 70),
                    proposal("Grab", "PM", 75),
                ],
                "Claude",
                "s1",
                None,
            )
            .await;
        let acme = added
            .iter()
            .find(|job| job.title == "PM" && job.company == "Acme")
            .map(|job| job.key.clone())
            .unwrap_or_default();
        let acme2 = added
            .iter()
            .find(|job| job.title == "Senior PM")
            .map(|job| job.key.clone())
            .unwrap_or_default();
        let grab = added
            .iter()
            .find(|job| job.company == "Grab")
            .map(|job| job.key.clone())
            .unwrap_or_default();
        let now = now_ms();
        assert_eq!(jobs.check_pace(&acme, now).await, Ok(()));
        jobs.move_to(&acme, Stage::Approved, "Approved").await;
        assert!(matches!(
            jobs.check_pace(&acme2, now).await,
            Err(PaceRefusal::Employer { .. })
        ));
        assert_eq!(
            jobs.submit_approved("s1", "boards.greenhouse.io", now)
                .await,
            Some(acme.clone())
        );
        assert_eq!(
            jobs.submit_approved("s2", "boards.greenhouse.io", now)
                .await,
            None
        );
        jobs.update(&acme, |job| {
            job.stage = Stage::Submitted;
            job.submitted = Some(SubmittedCopy {
                at_ms: now,
                confirmation: Some("GH-123".into()),
                url: None,
                draft: Draft::default(),
                page_values: vec![],
            });
        })
        .await;
        assert_eq!(
            jobs.submit_approved("s1", "boards.greenhouse.io", now)
                .await,
            None
        );
        assert!(matches!(
            jobs.check_pace(&grab, now).await,
            Err(PaceRefusal::Daily { cap: 1, .. })
        ));
        Ok(())
    }
}
