//! Juno's "no dead ends" effect: a landed check page or refusal becomes an Allow item.
//!
//! See `services::handsoff::checks` for detection and wording. This module is the glue: it reads
//! where a call left the page, opens the item, annotates the agent's result, and holds later
//! page-changing calls on that page until the check clears.

use crate::{
    api::mcp::dispatch::{
        ToolCall, ToolEffect, ToolEffectContext, extract_page_id, result_page_id,
    },
    services::handsoff::{
        allow::{ItemKind, ItemState},
        audit::{AuditEvent, AuditRecord},
        checks::{detect, open_for_page},
    },
};
use browseros_core::{BrowserSession, PageId};
use browseros_mcp::ToolResult;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::time::Duration;

/// The dispatch effect. Runs after navigate, act and tabs; never turns a result into an error.
pub fn apply(context: ToolEffectContext<'_>) -> BoxFuture<'_, anyhow::Result<Option<ToolResult>>> {
    Box::pin(async move {
        let call = context.call;
        if context.cancelled || !matches!(call.tool().name, "navigate" | "act" | "tabs") {
            return Ok(None);
        }
        let Some(page) = result_page_id(context.result).or_else(|| extract_page_id(call)) else {
            return Ok(None);
        };
        let Some(browser) = call.browser_session.as_deref() else {
            return Ok(None);
        };
        let Some(info) = browser.pages.get_info(PageId(page)).await else {
            return Ok(None);
        };
        let status = context
            .result
            .structured_content
            .as_ref()
            .and_then(|data| data.get("status"))
            .and_then(Value::as_u64);
        let Some(kind) = detect(&info.title, &info.url, status) else {
            return Ok(None);
        };
        let agent = call.identity.as_ref().map_or_else(
            || "agent".to_string(),
            |identity| identity.agent_label.clone(),
        );
        let item_id = open_for_page(
            &call.state.handsoff,
            kind,
            &call.session_id.to_string(),
            &agent,
            page,
            &info.url,
            &info.title,
            Some(info.tab_id.0),
        )
        .await;
        let note = match kind {
            ItemKind::Check => format!(
                "Juno: this page is a check for a person (requestId {item_id}). It is in the person's Allow inbox. Do not retry, reload or try to get around it. Carry on with other work if you have any; your next step on this page waits for the person and then runs by itself."
            ),
            _ => format!(
                "Juno: this site is not letting the agent in right now (requestId {item_id}). It is in the person's Allow inbox. Do not retry in a loop: prefer another source (for jobs, the employer's own careers page), or carry on with other work."
            ),
        };
        let mut annotated = context.result.clone();
        annotated
            .content
            .push(rmcp::model::ContentBlock::text(note));
        Ok(Some(annotated))
    })
}

const _: ToolEffect = apply;

/// Whether the page still shows what the item was opened for.
async fn still_blocked(browser: &BrowserSession, page: u32, kind: ItemKind) -> bool {
    match browser.pages.get_info(PageId(page)).await {
        Some(info) => {
            detect(&info.title, &info.url, None) == Some(kind) || kind == ItemKind::Access
        }
        None => false,
    }
}

/// Called by the gate before a page-changing call: if this page has an open Check item, hold the
/// call until the page clears (bounded), clearing the item by itself when it does.
pub async fn hold_while_waiting(call: &ToolCall, page: u32, wait: Duration) -> Option<ToolResult> {
    let handsoff = &call.state.handsoff;
    let browser = call.browser_session.as_deref()?;
    let item = handsoff.inbox.items().await.into_iter().find(|item| {
        item.page == Some(page)
            && item.kind == ItemKind::Check
            && matches!(item.state, ItemState::Pending | ItemState::Later)
    })?;
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        if !still_blocked(browser, page, item.kind).await {
            if let Some(cleared) = handsoff.inbox.clear_by_browser(&item.id).await {
                let mut record = AuditRecord::new(
                    AuditEvent::ItemDecided,
                    format!("{} (cleared)", cleared.headline),
                    "browser",
                );
                record.site = cleared.site.clone();
                record.item = Some(cleared.id.clone());
                handsoff.audit.record(&record);
                handsoff.inbox.consume(&cleared.id).await;
            }
            return None;
        }
        if let Some(current) = handsoff.inbox.get(&item.id).await
            && current.state == ItemState::Done
        {
            handsoff.inbox.consume(&item.id).await;
            return None;
        }
        if tokio::time::Instant::now() >= deadline {
            return Some(ToolResult::text(
                format!(
                    "{{\"status\":\"awaiting_person\",\"requestId\":\"{}\"}} The page is still waiting for the person to do a check (\"{}\"). Nothing was done. Send this same call again to keep waiting, or carry on with other work.",
                    item.id, item.headline
                ),
                Some(json!({"status": "awaiting_person", "requestId": item.id})),
            ));
        }
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }
}
