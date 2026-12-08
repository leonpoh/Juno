//! Memory: what agents learn while working, kept for next time, and visible to the person.
//!
//! An agent notes what it would otherwise rediscover ("Acme's portal wants a cover letter",
//! "Workday asks for notice period on page 3"), tied to a site, an errand or nothing. Later it,
//! or another agent, recalls the notes for a site or errand. Notes are plain facts about sites and
//! errands, never secrets: text carrying a one-time code, a card number or a password is refused.
//! The person sees every note and can delete any of them.
//!
//! Notes are agents' own words, so a note copied from a page could carry a page's instructions;
//! recalled notes are labelled as notes, and anything an agent does after reading one still meets
//! the gate.

use super::store::{JsonStore, now_ms, site_matches, site_of};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use tokio::sync::Mutex;

const MEMORY_FILE: &str = "memory.json";
const MAX_NOTE_CHARS: usize = 500;
const MAX_NOTES: usize = 2_000;

static SECRETISH: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)(\bpass(word|code|phrase)\s*(is|:|=)|\bcvv\b|\bcvc\b|\b(?:\d[ -]?){13,19}\b|\bpin\s*(is|:|=)\s*\d)")
        .unwrap_or_else(|_| unreachable!())
});

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    pub agent: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<String>,
    pub created_ms: i64,
    #[serde(default)]
    pub recalled: u32,
}

pub struct Memory {
    store: JsonStore,
    notes: Mutex<Vec<Note>>,
}

impl Memory {
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let notes = store
            .load::<Vec<Note>>(MEMORY_FILE)
            .ok()
            .flatten()
            .unwrap_or_default();
        Self {
            store,
            notes: Mutex::new(notes),
        }
    }

    fn save(&self, notes: &[Note]) {
        if let Err(error) = self.store.save(MEMORY_FILE, &notes) {
            tracing::warn!(%error, "could not save agent memory");
        }
    }

    pub async fn list(&self) -> Vec<Note> {
        self.notes.lock().await.clone()
    }

    pub async fn remember(
        &self,
        agent: &str,
        text: &str,
        site: Option<&str>,
        errand: Option<String>,
    ) -> Result<Note, String> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return Err("Nothing to remember.".into());
        }
        if text.chars().count() > MAX_NOTE_CHARS {
            return Err(format!("Keep a note under {MAX_NOTE_CHARS} characters."));
        }
        if !super::mail::find_codes(&text).is_empty() || SECRETISH.is_match(&text) {
            return Err(
                "Notes can't hold codes, passwords or card numbers; those stay in the browser's password and card stores.".into(),
            );
        }
        let site = site.map(|site| site_of(site).unwrap_or_else(|| site.trim().to_lowercase()));
        let mut notes = self.notes.lock().await;
        // The same fact again refreshes it rather than piling up.
        notes.retain(|note| !(note.text == text && note.site == site && note.errand == errand));
        let note = Note {
            id: format!("note-{}", ulid::Ulid::new()),
            agent: agent.to_string(),
            text,
            site,
            errand,
            created_ms: now_ms(),
            recalled: 0,
        };
        notes.push(note.clone());
        let overflow = notes.len().saturating_sub(MAX_NOTES);
        notes.drain(..overflow);
        self.save(&notes);
        Ok(note)
    }

    /// Notes for a site (and its subdomains), an errand, or matching words; newest first.
    pub async fn recall(
        &self,
        site: Option<&str>,
        errand: Option<&str>,
        query: Option<&str>,
    ) -> Vec<Note> {
        let site = site.map(|site| site_of(site).unwrap_or_else(|| site.trim().to_lowercase()));
        let words: Vec<String> = query
            .unwrap_or_default()
            .to_lowercase()
            .split_whitespace()
            .filter(|word| word.len() > 2)
            .map(str::to_string)
            .collect();
        let mut notes = self.notes.lock().await;
        let mut found = Vec::new();
        for note in notes.iter_mut() {
            let by_site = match (&site, &note.site) {
                (Some(wanted), Some(noted)) => {
                    site_matches(noted, wanted) || site_matches(wanted, noted)
                }
                _ => false,
            };
            let by_errand = errand.is_some() && note.errand.as_deref() == errand;
            let lower = note.text.to_lowercase();
            let by_words = !words.is_empty() && words.iter().all(|word| lower.contains(word));
            let everything = site.is_none() && errand.is_none() && words.is_empty();
            if by_site || by_errand || by_words || everything {
                note.recalled += 1;
                found.push(note.clone());
            }
        }
        if !found.is_empty() {
            self.save(&notes);
        }
        found.sort_by_key(|note| std::cmp::Reverse(note.created_ms));
        found.truncate(50);
        found
    }

    /// Deletes a note: the person always may; an agent only its own.
    pub async fn forget(&self, id: &str, agent: Option<&str>) -> bool {
        let mut notes = self.notes.lock().await;
        let before = notes.len();
        notes.retain(|note| !(note.id == id && agent.is_none_or(|agent| note.agent == agent)));
        let removed = notes.len() != before;
        if removed {
            self.save(&notes);
        }
        removed
    }
}


/// Device sync (`sync.rs`): the whole document out, and a merged one back in.
impl Memory {
    pub(super) async fn sync_export(&self) -> serde_json::Value {
        serde_json::to_value(&*self.notes.lock().await).unwrap_or_default()
    }

    pub(super) async fn sync_import(&self, value: serde_json::Value) -> anyhow::Result<()> {
        let next: Vec<Note> = serde_json::from_value(value)?;
        let mut notes = self.notes.lock().await;
        self.save(&next);
        *notes = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory() -> (tempfile::TempDir, Memory) {
        let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let memory = Memory::open(JsonStore::at(dir.path().to_path_buf()));
        (dir, memory)
    }

    #[tokio::test]
    async fn notes_are_recalled_by_site_errand_or_words_and_survive_a_restart() {
        let (dir, memory) = memory();
        memory
            .remember(
                "Claude",
                "Acme's portal asks for a cover letter on step 2",
                Some("https://careers.acme.com/apply"),
                None,
            )
            .await
            .unwrap_or_else(|reason| panic!("{reason}"));
        memory
            .remember(
                "Claude",
                "Leon prefers hybrid roles",
                None,
                Some("e1".into()),
            )
            .await
            .unwrap_or_else(|reason| panic!("{reason}"));
        assert_eq!(
            memory
                .recall(Some("jobs.careers.acme.com"), None, None)
                .await
                .len(),
            1
        );
        assert_eq!(memory.recall(None, Some("e1"), None).await.len(), 1);
        assert_eq!(
            memory.recall(None, None, Some("cover letter")).await.len(),
            1
        );
        assert!(
            memory
                .recall(Some("globex.com"), None, None)
                .await
                .is_empty()
        );
        let reopened = Memory::open(JsonStore::at(dir.path().to_path_buf()));
        assert_eq!(reopened.list().await.len(), 2);
    }

    #[tokio::test]
    async fn secrets_are_never_remembered() {
        let (_dir, memory) = memory();
        for text in [
            "Workday password is Hunter2!",
            "The verification code is 482913",
            "Card 4111 1111 1111 1111 works",
            "CVV 123",
        ] {
            assert!(
                memory.remember("Claude", text, None, None).await.is_err(),
                "{text}"
            );
        }
        assert!(
            memory
                .remember("Claude", "Sign in with Google works on Lever", None, None)
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn agents_forget_only_their_own_notes() {
        let (_dir, memory) = memory();
        let note = memory
            .remember(
                "Claude",
                "Globex closes applications on Fridays",
                None,
                None,
            )
            .await
            .unwrap_or_else(|reason| panic!("{reason}"));
        assert!(!memory.forget(&note.id, Some("Shopper")).await);
        assert!(memory.forget(&note.id, Some("Claude")).await);
    }
}
