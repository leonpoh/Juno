//! Proof and undo: what Juno keeps after an agent does something that can't be taken back.
//!
//! ```text
//!  gate::evaluate lets an irreversible step through (approved, or allowed by a rule)
//!      └─► Proofs::expect(session, page)           what was done, where, by whom
//!  the step runs; the handsoff-proof effect sees its result
//!      └─► Proofs::take_expected ─► reads the page, screenshots it ─► Proofs::save
//!          └─► an Update to the person: the confirmation Juno saw, or that it saw none
//! ```
//!
//! A proof is the page after the step: its address, the confirmation lines ("Thanks, your
//! application was received", "Order #1234"), with codes masked, and a screenshot kept on the
//! computer (never sent to the model). Every proof says how it could be undone. Juno can't undo
//! things on other sites itself, so the person's "Undo" asks an agent to do it, and that agent's
//! steps meet the gate like any other. Things Juno keeps itself (settings, calendar holds, notes,
//! watches) are undone directly on their own screens.

use super::{
    classify::ActionKind,
    store::{JsonStore, now_ms},
};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::LazyLock};
use tokio::sync::Mutex;

const PROOFS_FILE: &str = "proofs.json";
const PROOF_DIR: &str = "proofs";
const MAX_PROOFS: usize = 1_000;
/// How long after the gate lets a step through its result may still be taken as its proof.
const EXPECT_MS: i64 = 3 * 60 * 1000;
const MAX_CONFIRMATION_LINES: usize = 3;
const MAX_LINE_CHARS: usize = 200;

/// Mail sites, where an irreversible "submit" is sending an email.
const MAIL_SITES: &[&str] = &[
    "mail.google.com",
    "outlook.live.com",
    "outlook.office.com",
    "outlook.office365.com",
    "mail.yahoo.com",
    "app.fastmail.com",
    "mail.proton.me",
];

static CONFIRMATION: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?i)(thank you|thanks for|thanks!|submitted|received|confirm(ed|ation)|order (number|no\.?|#)|reference (number|no\.?|#|:)|booking (number|reference)|we('ll| will) be in touch|success(fully)?|has been sent|was sent|message sent|account (has been |was )?created|welcome to|payment (complete|successful|received)|deleted|removed)",
    )
    .unwrap_or_else(|_| unreachable!())
});

/// An irreversible step the gate let through, waiting for its result.
#[derive(Clone, Debug)]
pub struct Expected {
    pub session: String,
    pub agent: String,
    pub page: u32,
    pub kind: ActionKind,
    pub action: String,
    pub site: Option<String>,
    pub errand: Option<String>,
    /// The approval card, or the rule, that let it through.
    pub approved_by: String,
    pub at_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UndoHow {
    /// The person can ask an agent to undo it on the site.
    Agent,
    /// It can't be undone.
    Cannot,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Undo {
    pub how: UndoHow,
    /// What undoing means here, in the person's words.
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UndoState {
    /// The person asked; no agent has taken it yet.
    Asked,
    Working,
    Done,
    /// The agent couldn't (the site doesn't allow it, it's too late).
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoRequest {
    pub state: UndoState,
    pub asked_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Proof {
    pub id: String,
    pub kind: ActionKind,
    /// "Submit \"Submit application\" on boards.greenhouse.io".
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    pub url: String,
    pub title: String,
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<String>,
    pub approved_by: String,
    pub at_ms: i64,
    /// Confirmation lines seen on the page afterwards, codes masked. Empty when none was seen.
    #[serde(default)]
    pub confirmation: Vec<String>,
    /// The screenshot's file name under `proofs/`, if one was taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshot: Option<String>,
    pub undo: Undo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_request: Option<UndoRequest>,
}

impl Proof {
    #[must_use]
    pub fn confirmed(&self) -> bool {
        !self.confirmation.is_empty()
    }
}

/// How a step of this kind, on this site, could be undone.
#[must_use]
pub fn undo_for(kind: ActionKind, site: Option<&str>) -> Undo {
    let agent = |text: &str| Undo {
        how: UndoHow::Agent,
        text: text.into(),
    };
    let cannot = |text: &str| Undo {
        how: UndoHow::Cannot,
        text: text.into(),
    };
    let mail = site.is_some_and(|site| MAIL_SITES.contains(&site));
    match kind {
        ActionKind::Submit if mail => cannot(
            "An email can't be unsent. An agent can send a short correction, which you'd approve first.",
        ),
        ActionKind::Submit => agent(
            "An agent can withdraw it on the site, where the site allows that. You approve that step.",
        ),
        ActionKind::Pay => agent(
            "An agent can ask the shop to cancel or refund the order. You approve each step; refunds go back to the same card.",
        ),
        ActionKind::CreateAccount => {
            agent("An agent can close the account. You approve that step.")
        }
        ActionKind::ChangeAccount => agent("An agent can change it back. You approve that step."),
        ActionKind::ShareFile => agent(
            "An agent can remove the file from the site, where the site allows that. Anyone who already downloaded it keeps their copy.",
        ),
        ActionKind::Delete => cannot("It was deleted on the site; Juno can't bring it back."),
        _ => cannot("Nothing to undo."),
    }
}

/// The page's confirmation lines, codes masked: at most three short lines.
#[must_use]
pub fn confirmation_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for line in text.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() || !CONFIRMATION.is_match(&line) || lines.contains(&line) {
            continue;
        }
        let line = super::mail::mask(&line).0;
        let line: String = line.chars().take(MAX_LINE_CHARS).collect();
        lines.push(line);
        if lines.len() == MAX_CONFIRMATION_LINES {
            break;
        }
    }
    lines
}

pub struct Proofs {
    store: JsonStore,
    expected: Mutex<HashMap<(String, u32), Expected>>,
    proofs: Mutex<Vec<Proof>>,
}

impl Proofs {
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let proofs = store
            .load::<Vec<Proof>>(PROOFS_FILE)
            .ok()
            .flatten()
            .unwrap_or_default();
        Self {
            store,
            expected: Mutex::new(HashMap::new()),
            proofs: Mutex::new(proofs),
        }
    }

    fn save_all(&self, proofs: &[Proof]) {
        if let Err(error) = self.store.save(PROOFS_FILE, &proofs) {
            tracing::warn!(%error, "could not save proofs");
        }
    }

    /// Called by the gate as it lets an irreversible step through on a page.
    pub async fn expect(&self, expected: Expected) {
        let mut waiting = self.expected.lock().await;
        let now = now_ms();
        waiting.retain(|_, old| now - old.at_ms < EXPECT_MS);
        waiting.insert((expected.session.clone(), expected.page), expected);
    }

    /// The step the gate let through on this page, if its result hasn't been taken yet.
    pub async fn take_expected(&self, session: &str, page: u32) -> Option<Expected> {
        let expected = self
            .expected
            .lock()
            .await
            .remove(&(session.to_string(), page))?;
        (now_ms() - expected.at_ms < EXPECT_MS).then_some(expected)
    }

    /// Keeps a proof for a step, with the page as it was afterwards.
    pub async fn record(
        &self,
        expected: Expected,
        url: &str,
        title: &str,
        page_text: &str,
        screenshot: Option<(&[u8], &str)>,
    ) -> Proof {
        let id = format!("proof-{}", ulid::Ulid::new());
        let screenshot = match screenshot {
            Some((bytes, extension)) => {
                let name = format!("{id}.{extension}");
                let _ = std::fs::create_dir_all(self.store.path(PROOF_DIR));
                match self.store.save_bytes(&format!("{PROOF_DIR}/{name}"), bytes) {
                    Ok(()) => Some(name),
                    Err(error) => {
                        tracing::warn!(%error, "could not save a proof screenshot");
                        None
                    }
                }
            }
            None => None,
        };
        let proof = Proof {
            undo: undo_for(expected.kind, expected.site.as_deref()),
            id,
            kind: expected.kind,
            action: expected.action,
            site: expected.site,
            url: super::mail::mask(url).0,
            title: title.chars().take(200).collect(),
            agent: expected.agent,
            errand: expected.errand,
            approved_by: expected.approved_by,
            at_ms: now_ms(),
            confirmation: confirmation_lines(page_text),
            screenshot,
            undo_request: None,
        };
        let mut proofs = self.proofs.lock().await;
        proofs.push(proof.clone());
        if proofs.len() > MAX_PROOFS {
            let overflow = proofs.len() - MAX_PROOFS;
            for old in proofs.drain(..overflow) {
                if let Some(name) = old.screenshot {
                    let _ = std::fs::remove_file(self.store.path(&format!("{PROOF_DIR}/{name}")));
                }
            }
        }
        self.save_all(&proofs);
        proof
    }

    /// Newest first.
    pub async fn list(&self) -> Vec<Proof> {
        let mut proofs = self.proofs.lock().await.clone();
        proofs.reverse();
        proofs
    }

    pub async fn get(&self, id: &str) -> Option<Proof> {
        self.proofs
            .lock()
            .await
            .iter()
            .find(|proof| proof.id == id)
            .cloned()
    }

    pub fn screenshot_path(&self, name: &str) -> std::path::PathBuf {
        self.store.path(&format!("{PROOF_DIR}/{name}"))
    }

    async fn change(
        &self,
        id: &str,
        change: impl FnOnce(&mut Proof) -> Result<(), String>,
    ) -> Result<Proof, String> {
        let mut proofs = self.proofs.lock().await;
        let proof = proofs
            .iter_mut()
            .find(|proof| proof.id == id)
            .ok_or_else(|| format!("There's no proof {id}."))?;
        change(proof)?;
        let proof = proof.clone();
        self.save_all(&proofs);
        Ok(proof)
    }

    /// The person asks for a step to be undone. Only steps an agent can undo, once at a time.
    pub async fn ask_undo(&self, id: &str, note: Option<String>) -> Result<Proof, String> {
        self.change(id, |proof| {
            if proof.undo.how == UndoHow::Cannot {
                return Err(proof.undo.text.clone());
            }
            if proof.undo_request.as_ref().is_some_and(|request| {
                matches!(request.state, UndoState::Asked | UndoState::Working)
            }) {
                return Err("An undo is already under way.".into());
            }
            proof.undo_request = Some(UndoRequest {
                state: UndoState::Asked,
                asked_ms: now_ms(),
                note,
                agent: None,
                outcome: None,
                finished_ms: None,
            });
            Ok(())
        })
        .await
    }

    /// Undo requests no agent has taken yet.
    pub async fn asked(&self) -> Vec<Proof> {
        self.proofs
            .lock()
            .await
            .iter()
            .filter(|proof| {
                proof
                    .undo_request
                    .as_ref()
                    .is_some_and(|request| request.state == UndoState::Asked)
            })
            .cloned()
            .collect()
    }

    /// An agent takes an undo request, so two agents never undo the same step.
    pub async fn take_undo(&self, id: &str, agent: &str) -> Result<Proof, String> {
        self.change(id, |proof| match proof.undo_request.as_mut() {
            Some(request) if request.state == UndoState::Asked => {
                request.state = UndoState::Working;
                request.agent = Some(agent.to_string());
                Ok(())
            }
            Some(request) if request.agent.as_deref() == Some(agent) => Ok(()),
            Some(_) => Err("Another agent has this undo, or it's finished.".into()),
            None => Err("The person hasn't asked for this to be undone.".into()),
        })
        .await
    }

    /// The agent that took an undo says how it went.
    pub async fn finish_undo(
        &self,
        id: &str,
        agent: &str,
        done: bool,
        outcome: String,
    ) -> Result<Proof, String> {
        self.change(id, |proof| match proof.undo_request.as_mut() {
            Some(request)
                if request.state == UndoState::Working
                    && request.agent.as_deref() == Some(agent) =>
            {
                request.state = if done {
                    UndoState::Done
                } else {
                    UndoState::Failed
                };
                request.outcome = Some(super::mail::mask(&outcome).0);
                request.finished_ms = Some(now_ms());
                Ok(())
            }
            _ => Err("Take the undo first (action \"take\").".into()),
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proofs() -> (tempfile::TempDir, Proofs) {
        let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let proofs = Proofs::open(JsonStore::at(dir.path().to_path_buf()));
        (dir, proofs)
    }

    fn expected(kind: ActionKind, site: &str) -> Expected {
        Expected {
            session: "s1".into(),
            agent: "Claude".into(),
            page: 7,
            kind,
            action: format!("Submit on {site}"),
            site: Some(site.into()),
            errand: None,
            approved_by: "Review card".into(),
            at_ms: now_ms(),
        }
    }

    #[test]
    fn finds_confirmation_lines_and_masks_codes() {
        let page = "Acme Careers\nHome  Jobs\nThank you,   Leon! Your application was received.\nYour reference number: 882913\nPrivacy";
        let lines = confirmation_lines(page);
        assert_eq!(lines[0], "Thank you, Leon! Your application was received.");
        assert!(lines[1].starts_with("Your reference number"));
        assert!(confirmation_lines("Apply now\nUpload your CV").is_empty());
    }

    #[test]
    fn undo_depends_on_what_was_done() {
        assert_eq!(
            undo_for(ActionKind::Submit, Some("boards.greenhouse.io")).how,
            UndoHow::Agent
        );
        assert_eq!(
            undo_for(ActionKind::Submit, Some("mail.google.com")).how,
            UndoHow::Cannot
        );
        assert_eq!(
            undo_for(ActionKind::Delete, Some("x.test")).how,
            UndoHow::Cannot
        );
        assert_eq!(
            undo_for(ActionKind::Pay, Some("shop.test")).how,
            UndoHow::Agent
        );
    }

    #[tokio::test]
    async fn an_expected_step_is_taken_once_for_its_page() {
        let (_dir, proofs) = proofs();
        proofs
            .expect(expected(ActionKind::Submit, "acme.test"))
            .await;
        assert!(proofs.take_expected("s1", 8).await.is_none());
        assert!(proofs.take_expected("s2", 7).await.is_none());
        assert!(proofs.take_expected("s1", 7).await.is_some());
        assert!(proofs.take_expected("s1", 7).await.is_none());
    }

    #[tokio::test]
    async fn undo_is_asked_taken_by_one_agent_and_finished() {
        let (_dir, proofs) = proofs();
        let proof = proofs
            .record(
                expected(ActionKind::Submit, "acme.test"),
                "https://acme.test/thanks",
                "Thanks",
                "Thanks for applying",
                Some((b"jpg", "jpg")),
            )
            .await;
        assert!(proof.confirmed());
        assert!(
            proofs
                .screenshot_path(proof.screenshot.as_deref().unwrap_or_default())
                .exists()
        );
        assert!(proofs.take_undo(&proof.id, "Claude").await.is_err());
        proofs
            .ask_undo(&proof.id, Some("Wrong role".into()))
            .await
            .unwrap_or_else(|_| unreachable!());
        assert!(proofs.ask_undo(&proof.id, None).await.is_err());
        assert_eq!(proofs.asked().await.len(), 1);
        proofs
            .take_undo(&proof.id, "Claude")
            .await
            .unwrap_or_else(|_| unreachable!());
        assert!(proofs.take_undo(&proof.id, "Helper").await.is_err());
        assert!(
            proofs
                .finish_undo(&proof.id, "Helper", true, "x".into())
                .await
                .is_err()
        );
        let done = proofs
            .finish_undo(&proof.id, "Claude", true, "Withdrawn on the site".into())
            .await
            .unwrap_or_else(|_| unreachable!());
        assert_eq!(
            done.undo_request.map(|request| request.state),
            Some(UndoState::Done)
        );
        assert!(proofs.asked().await.is_empty());

        let mail = proofs
            .record(
                expected(ActionKind::Submit, "mail.google.com"),
                "https://mail.google.com/",
                "Inbox",
                "Message sent",
                None,
            )
            .await;
        assert!(proofs.ask_undo(&mail.id, None).await.is_err());
    }
}
