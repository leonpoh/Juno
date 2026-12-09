//! "Show me": point at the exact control an inbox item is about, in the live tab.
//!
//! Show, don't tell (features.md §7). When the person taps an item, the cockpit calls
//! `POST /api/v1/handsoff/allow/{id}/show`; this brings the item's tab to the front and draws a
//! spotlight on the control (`spotlight.js`): the rest of the page dims, the control gets a ring
//! and a one-line hint. The control is found by the node the agent's snapshot saw, else by the
//! selector the embedded-check probe recorded, else by role and accessible name.
//!
//! The spotlight only draws, in BrowserOS's isolated world, so the page can neither see nor fake
//! it, and it never clicks for the person: approving stays in Juno, checks stay with the person.

use super::allow::AllowItem;
use browseros_core::{BrowserSession, PageId, PageJs, TabId};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

const SPOTLIGHT: &str = include_str!("spotlight.js");

#[derive(Debug, Deserialize)]
struct Shown {
    shown: bool,
}

/// What happened when the person asked to be shown.
#[derive(Debug, PartialEq, Eq)]
pub enum ShowOutcome {
    /// The tab is in front and the control is ringed.
    Pointed,
    /// The tab is in front, but the control could not be found (the page moved on).
    TabOnly,
    /// The item has no tab, or the tab is gone.
    NoTab,
}

/// The hint next to the control. Approvals are decided in Juno, never by clicking the page's
/// button, so their hint says so.
#[must_use]
pub fn hint_for(item: &AllowItem) -> String {
    if let Some(target) = &item.target
        && !target.hint.is_empty()
    {
        return target.hint.clone();
    }
    match item.kind {
        super::allow::ItemKind::Approve => {
            "The agent will press this once you approve in Juno".into()
        }
        super::allow::ItemKind::SignIn => "Sign in here; the agent carries on after".into(),
        super::allow::ItemKind::Check => "Do the check here; the agent carries on after".into(),
        _ => item.headline.clone(),
    }
}

/// Brings the item's tab forward and points at its control.
pub async fn show(browser: &BrowserSession, item: &AllowItem) -> ShowOutcome {
    show_target(
        browser,
        item.page,
        item.browser_tab_id,
        &item.target.clone().unwrap_or_default(),
        &hint_for(item),
        true,
    )
    .await
}

/// Points at a control in a tab, found by node, selector, or role and name. `activate` brings
/// the tab to the front first; without it the ring is drawn wherever the tab is (Activity uses
/// that on hover, and activates on click).
pub async fn show_target(
    browser: &BrowserSession,
    page: Option<u32>,
    tab: Option<i64>,
    target: &super::allow::ItemTarget,
    hint: &str,
    activate: bool,
) -> ShowOutcome {
    let page = match (page, tab) {
        (Some(page), _) => Some(PageId(page)),
        (None, Some(tab)) => browser
            .pages
            .get_info_by_tab(TabId(tab))
            .await
            .map(|info| info.page_id),
        _ => None,
    };
    let Some(page) = page else {
        return ShowOutcome::NoTab;
    };
    let Some(info) = browser.pages.get_info(page.clone()).await else {
        return ShowOutcome::NoTab;
    };
    if activate
        && let Err(error) = browser
            .cdp("Browser.activateTab", json!({"tabId": info.tab_id.0}), None)
            .await
    {
        tracing::debug!(%error, "could not bring the tab to the front");
    }
    let Ok(session) = browser.pages.get_session(page).await else {
        return ShowOutcome::TabOnly;
    };
    let args = [
        Value::String(hint.to_string()),
        target.css.clone().map_or(Value::Null, Value::String),
        Value::String(target.role.clone()),
        Value::String(target.name.clone()),
    ];
    let js = PageJs::isolated(&session.session).timeout(Duration::from_secs(3));
    // The node first; it goes stale when the page re-renders, so fall back to finding it again.
    let by_node = match target.node {
        Some(node) => js
            .call::<Shown>(node, SPOTLIGHT, &args)
            .await
            .ok()
            .is_some_and(|shown| shown.shown),
        None => false,
    };
    if by_node {
        return ShowOutcome::Pointed;
    }
    let call = format!("({SPOTLIGHT}).apply(null, {})", Value::Array(args.to_vec()));
    match js.eval::<Shown>(&call).await {
        Ok(shown) if shown.shown => ShowOutcome::Pointed,
        _ => ShowOutcome::TabOnly,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::handsoff::allow::{AllowInbox, ItemKind, ItemTarget, OpenItem};

    #[tokio::test]
    async fn hints_prefer_the_item_target_and_never_ask_to_click_an_approval() {
        let inbox = AllowInbox::new();
        let (approve, _) = inbox
            .open(OpenItem {
                kind: Some(ItemKind::Approve),
                fingerprint: "a".into(),
                headline: "Pay on shop.test?".into(),
                ..OpenItem::default()
            })
            .await;
        assert!(hint_for(&approve).contains("approve in Juno"));
        let (check, _) = inbox
            .open(OpenItem {
                kind: Some(ItemKind::Check),
                fingerprint: "c".into(),
                headline: "Acme wants to check you're human".into(),
                target: Some(ItemTarget {
                    css: Some("#human-check".into()),
                    hint: "Tick the box to show you are human".into(),
                    ..ItemTarget::default()
                }),
                ..OpenItem::default()
            })
            .await;
        assert_eq!(hint_for(&check), "Tick the box to show you are human");
    }
}
