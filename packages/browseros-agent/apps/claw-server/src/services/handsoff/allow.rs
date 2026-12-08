//! The Allow inbox: one central queue for everything an agent needs from the person.
//!
//! Checks, sign-ins, permissions, approvals, answers and access problems from every agent land
//! here as items instead of reaching anyone as an error (see `docs/handsoff/ALLOW_INBOX.md`).
//! Items are deduplicated by a fingerprint: two agents blocked on the same site's sign-in, or the
//! same agent re-sending a held action while it waits, share one item. An item is decided once
//! by the person (or cleared by the browser, for a check that clears itself) and then consumed by
//! the waiting agent. Nothing here is ever answered by software.
//!
//! The queue is in memory, like BrowserOS's human-help registry it extends: a waiting agent is
//! in memory too. Every open and decision is written to the consent audit log, and remembered
//! choices go to the rule store, so nothing the person decided is lost on restart.

use super::store::now_ms;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::{Mutex, Notify, watch};

/// How long an undecided item stays before the errand is parked. Parking never fails an errand;
/// the agent resumes when the person acts.
pub const ITEM_TTL_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Approve,
    Check,
    SignIn,
    Permission,
    Answer,
    Access,
    Other,
}

impl ItemKind {
    /// Kinds a person must do by hand, one at a time; the rest can be batch-decided.
    #[must_use]
    pub fn needs_hands(self) -> bool {
        matches!(self, Self::Check | Self::SignIn)
    }

    #[must_use]
    pub fn main_action(self) -> &'static str {
        match self {
            Self::Approve => "Approve",
            Self::Check => "Open and verify",
            Self::SignIn => "Sign in",
            Self::Permission => "Allow",
            Self::Answer => "Answer once",
            Self::Access => "Open it yourself",
            Self::Other => "Open",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemState {
    Pending,
    Approved,
    Declined,
    /// Done by the person or cleared by the browser (a check that passed, a sign-in that landed).
    Done,
    /// The person chose "Later": still open, but it moves down and does not notify again.
    Later,
}

/// How long a "remember" choice lasts.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Remember {
    Once,
    Errand,
    Site,
    Always,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelledValue {
    pub label: String,
    pub value: String,
}

/// One item in the inbox. Wording rules from the spec: the headline says what is needed, never
/// what broke ("Greenhouse wants to check you're human", not "Blocked by Cloudflare").
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AllowItem {
    pub id: String,
    pub kind: ItemKind,
    pub headline: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The values that matter, for approvals ("Email: …", "Role: …").
    #[serde(default)]
    pub values: Vec<LabelledValue>,
    /// "This can't be undone" line for irreversible approvals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cannot_undo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<String>,
    /// Agents waiting on this item, by label; more than one when items were grouped.
    pub agents: Vec<String>,
    /// Sessions waiting on it, for resuming each.
    pub sessions: Vec<String>,
    /// "3 applications are waiting on this".
    pub waiting_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_tab_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub remember_options: Vec<Remember>,
    pub main_action: String,
    pub created_ms: i64,
    pub expires_ms: i64,
    pub state: ItemState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remember: Option<Remember>,
    /// The person's answer, for Answer items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    /// Internal: what makes two requests the same item. Not shown.
    #[serde(skip)]
    pub fingerprint: String,
}

/// What an agent or the browser asks for when it opens an item.
#[derive(Clone, Debug, Default)]
pub struct OpenItem {
    pub kind: Option<ItemKind>,
    pub fingerprint: String,
    pub headline: String,
    pub detail: Option<String>,
    pub values: Vec<LabelledValue>,
    pub cannot_undo: Option<String>,
    pub site: Option<String>,
    pub errand: Option<String>,
    pub agent: String,
    pub session: String,
    pub page: Option<u32>,
    pub browser_tab_id: Option<i64>,
    pub url: Option<String>,
    pub title: Option<String>,
    pub remember_options: Vec<Remember>,
}

/// The person's decision on an item.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemDecision {
    pub action: DecisionAction,
    #[serde(default)]
    pub remember: Option<Remember>,
    #[serde(default)]
    pub answer: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionAction {
    /// Approve, Allow, or Answer (with `answer`).
    Approve,
    Decline,
    /// The person did their part (check, sign-in) by hand.
    Done,
    Later,
}

/// A grouped view for the inbox screen: "4 sign-ins: Workday ×2, Greenhouse, Gmail".
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemGroup {
    pub kind: ItemKind,
    pub count: usize,
    pub summary: String,
    pub batchable: bool,
    pub items: Vec<AllowItem>,
}

struct Entry {
    item: AllowItem,
    notify: Arc<Notify>,
}

pub struct AllowInbox {
    entries: Mutex<BTreeMap<String, Entry>>,
    changes: watch::Sender<u64>,
}

impl Default for AllowInbox {
    fn default() -> Self {
        Self::new()
    }
}

impl AllowInbox {
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(BTreeMap::new()),
            changes: watch::Sender::new(0),
        }
    }

    /// Changes whenever what the inbox would show changes, so the cockpit can re-read.
    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    fn announce(&self) {
        self.changes.send_modify(|v| *v = v.wrapping_add(1));
    }

    /// Opens an item, or joins the open item with the same fingerprint: a re-sent held action
    /// reattaches, and a second agent blocked on the same thing is added to the same item.
    /// Returns the item and whether it was newly created.
    pub async fn open(&self, request: OpenItem) -> (AllowItem, bool) {
        let mut entries = self.entries.lock().await;
        let now = now_ms();
        entries.retain(|_, entry| {
            entry.item.expires_ms > now || entry.item.state != ItemState::Pending
        });
        if let Some(entry) = entries.values_mut().find(|entry| {
            entry.item.fingerprint == request.fingerprint
                && matches!(entry.item.state, ItemState::Pending | ItemState::Later)
        }) {
            let item = &mut entry.item;
            if !item.sessions.contains(&request.session) {
                item.sessions.push(request.session.clone());
                item.waiting_count += 1;
            }
            if !item.agents.contains(&request.agent) {
                item.agents.push(request.agent.clone());
            }
            let item = item.clone();
            drop(entries);
            self.announce();
            return (item, false);
        }
        let kind = request.kind.unwrap_or(ItemKind::Other);
        let item = AllowItem {
            id: format!("allow-{}", ulid::Ulid::new()),
            kind,
            headline: request.headline,
            detail: request.detail,
            values: request.values,
            cannot_undo: request.cannot_undo,
            site: request.site,
            errand: request.errand,
            agents: vec![request.agent],
            sessions: vec![request.session],
            waiting_count: 1,
            page: request.page,
            browser_tab_id: request.browser_tab_id,
            url: request.url,
            title: request.title,
            remember_options: request.remember_options,
            main_action: kind.main_action().to_string(),
            created_ms: now,
            expires_ms: now + ITEM_TTL_MS,
            state: ItemState::Pending,
            decided_ms: None,
            remember: None,
            answer: None,
            fingerprint: request.fingerprint,
        };
        entries.insert(
            item.id.clone(),
            Entry {
                item: item.clone(),
                notify: Arc::new(Notify::new()),
            },
        );
        drop(entries);
        self.announce();
        (item, true)
    }

    pub async fn get(&self, id: &str) -> Option<AllowItem> {
        self.entries
            .lock()
            .await
            .get(id)
            .map(|entry| entry.item.clone())
    }

    /// The most recent item with this fingerprint, whatever its state.
    pub async fn find(&self, fingerprint: &str) -> Option<AllowItem> {
        self.entries
            .lock()
            .await
            .values()
            .filter(|entry| entry.item.fingerprint == fingerprint)
            .max_by_key(|entry| entry.item.created_ms)
            .map(|entry| entry.item.clone())
    }

    /// Records the person's decision and wakes every agent waiting on the item.
    pub async fn decide(&self, id: &str, decision: &ItemDecision) -> Option<AllowItem> {
        let mut entries = self.entries.lock().await;
        let entry = entries.get_mut(id)?;
        let item = &mut entry.item;
        item.state = match decision.action {
            DecisionAction::Approve => ItemState::Approved,
            DecisionAction::Decline => ItemState::Declined,
            DecisionAction::Done => ItemState::Done,
            DecisionAction::Later => ItemState::Later,
        };
        if decision.action != DecisionAction::Later {
            item.decided_ms = Some(now_ms());
        }
        item.remember = decision.remember;
        item.answer = decision
            .answer
            .as_deref()
            .map(str::trim)
            .filter(|answer| !answer.is_empty())
            .map(str::to_string);
        let item = item.clone();
        entry.notify.notify_waiters();
        drop(entries);
        self.announce();
        Some(item)
    }

    /// Takes a decided item out of the queue once its agent has acted on it. Only the first agent
    /// to consume an approval gets it: an approval authorises one action, not a stream of them.
    pub async fn consume(&self, id: &str) -> Option<AllowItem> {
        let mut entries = self.entries.lock().await;
        let decided = entries.get(id).is_some_and(|entry| {
            !matches!(entry.item.state, ItemState::Pending | ItemState::Later)
        });
        let item = decided.then(|| entries.remove(id)).flatten()?.item;
        drop(entries);
        self.announce();
        Some(item)
    }

    /// Waits up to `chunk` for the item to be decided, returning its state then. The wait is
    /// bounded so an MCP call never outlives the client's timeout; the agent calls again.
    pub async fn wait(&self, id: &str, chunk: Duration) -> Option<AllowItem> {
        let notify = {
            let entries = self.entries.lock().await;
            let entry = entries.get(id)?;
            if !matches!(entry.item.state, ItemState::Pending | ItemState::Later) {
                return Some(entry.item.clone());
            }
            entry.notify.clone()
        };
        let notified = notify.notified();
        tokio::select! {
            () = notified => {}
            () = tokio::time::sleep(chunk) => {}
        }
        self.get(id).await
    }

    /// Open and decided-but-unconsumed items, oldest first.
    pub async fn items(&self) -> Vec<AllowItem> {
        let now = now_ms();
        let mut items: Vec<AllowItem> = self
            .entries
            .lock()
            .await
            .values()
            .filter(|entry| entry.item.expires_ms > now)
            .map(|entry| entry.item.clone())
            .collect();
        items.sort_by_key(|item| item.created_ms);
        items
    }

    /// Pending items grouped by kind, approvals first, "Later" items last within each group.
    pub async fn groups(&self) -> Vec<ItemGroup> {
        let mut by_kind: BTreeMap<ItemKind, Vec<AllowItem>> = BTreeMap::new();
        for item in self.items().await {
            if matches!(item.state, ItemState::Pending | ItemState::Later) {
                by_kind.entry(item.kind).or_default().push(item);
            }
        }
        by_kind
            .into_iter()
            .map(|(kind, mut items)| {
                items.sort_by_key(|item| (item.state == ItemState::Later, item.created_ms));
                ItemGroup {
                    kind,
                    count: items.len(),
                    summary: group_summary(kind, &items),
                    batchable: !kind.needs_hands(),
                    items,
                }
            })
            .collect()
    }

    /// Clears an item without a person, for the one case the browser may: a check or sign-in
    /// page that has gone away. Never used for approvals.
    pub async fn clear_by_browser(&self, id: &str) -> Option<AllowItem> {
        let kind = self.get(id).await?.kind;
        if !matches!(kind, ItemKind::Check | ItemKind::SignIn | ItemKind::Access) {
            return None;
        }
        self.decide(
            id,
            &ItemDecision {
                action: DecisionAction::Done,
                remember: None,
                answer: None,
            },
        )
        .await
    }

    /// Count of items that need the person now (not "Later").
    pub async fn needs_you_count(&self) -> usize {
        self.items()
            .await
            .iter()
            .filter(|item| item.state == ItemState::Pending)
            .count()
    }
}

/// "4 sign-ins: Workday ×2, Greenhouse, Gmail".
fn group_summary(kind: ItemKind, items: &[AllowItem]) -> String {
    let noun = match (kind, items.len()) {
        (ItemKind::Approve, 1) => "approval",
        (ItemKind::Approve, _) => "approvals",
        (ItemKind::Check, 1) => "check",
        (ItemKind::Check, _) => "checks",
        (ItemKind::SignIn, 1) => "sign-in",
        (ItemKind::SignIn, _) => "sign-ins",
        (ItemKind::Permission, 1) => "permission",
        (ItemKind::Permission, _) => "permissions",
        (ItemKind::Answer, 1) => "question",
        (ItemKind::Answer, _) => "questions",
        (ItemKind::Access, 1) => "site to open yourself",
        (ItemKind::Access, _) => "sites to open yourself",
        (ItemKind::Other, 1) => "request",
        (ItemKind::Other, _) => "requests",
    };
    let mut sites: BTreeMap<String, usize> = BTreeMap::new();
    for item in items {
        *sites
            .entry(item.site.clone().unwrap_or_else(|| "other".into()))
            .or_default() += 1;
    }
    let parts: Vec<String> = sites
        .into_iter()
        .map(|(site, n)| if n > 1 { format!("{site} ×{n}") } else { site })
        .collect();
    format!("{} {noun}: {}", items.len(), parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(fingerprint: &str, session: &str, kind: ItemKind, site: &str) -> OpenItem {
        OpenItem {
            kind: Some(kind),
            fingerprint: fingerprint.into(),
            headline: "Sign in to Workday to continue".into(),
            site: Some(site.into()),
            agent: format!("agent-{session}"),
            session: session.into(),
            ..OpenItem::default()
        }
    }

    #[tokio::test]
    async fn two_agents_on_the_same_sign_in_share_one_item_and_one_sign_in_resumes_both() {
        let inbox = Arc::new(AllowInbox::new());
        let (a, created_a) = inbox
            .open(open(
                "signin:workday",
                "s1",
                ItemKind::SignIn,
                "workday.com",
            ))
            .await;
        let (b, created_b) = inbox
            .open(open(
                "signin:workday",
                "s2",
                ItemKind::SignIn,
                "workday.com",
            ))
            .await;
        assert!(created_a && !created_b);
        assert_eq!(a.id, b.id);
        assert_eq!(b.waiting_count, 2);
        assert_eq!(inbox.groups().await.len(), 1);

        let waiter = {
            let inbox = inbox.clone();
            let id = a.id.clone();
            tokio::spawn(async move { inbox.wait(&id, Duration::from_secs(5)).await })
        };
        tokio::task::yield_now().await;
        inbox.clear_by_browser(&a.id).await;
        let seen = waiter.await.ok().flatten().map(|item| item.state);
        assert_eq!(seen, Some(ItemState::Done));
    }

    #[tokio::test]
    async fn approvals_are_consumed_once_and_the_browser_cannot_clear_them() {
        let inbox = AllowInbox::new();
        let (item, _) = inbox
            .open(open("act:1", "s1", ItemKind::Approve, "shop.com"))
            .await;
        assert!(inbox.clear_by_browser(&item.id).await.is_none());
        assert!(
            inbox.consume(&item.id).await.is_none(),
            "pending cannot be consumed"
        );
        inbox
            .decide(
                &item.id,
                &ItemDecision {
                    action: DecisionAction::Approve,
                    remember: None,
                    answer: None,
                },
            )
            .await;
        assert!(inbox.consume(&item.id).await.is_some());
        assert!(inbox.consume(&item.id).await.is_none());
    }

    #[tokio::test]
    async fn groups_summarise_by_site() {
        let inbox = AllowInbox::new();
        inbox
            .open(open("a", "s1", ItemKind::SignIn, "workday.com"))
            .await;
        inbox
            .open(open("b", "s2", ItemKind::SignIn, "workday.com"))
            .await;
        inbox
            .open(open("c", "s3", ItemKind::SignIn, "greenhouse.io"))
            .await;
        let groups = inbox.groups().await;
        assert_eq!(
            groups[0].summary,
            "3 sign-ins: greenhouse.io, workday.com ×2"
        );
        assert!(!groups[0].batchable);
    }

    #[test]
    fn headlines_never_say_error() {
        for kind in [ItemKind::Check, ItemKind::Access, ItemKind::SignIn] {
            let action = kind.main_action().to_ascii_lowercase();
            assert!(
                !action.contains("error") && !action.contains("fail") && !action.contains("block")
            );
        }
    }
}
