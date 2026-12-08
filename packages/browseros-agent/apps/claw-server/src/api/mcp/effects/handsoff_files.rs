//! Juno's downloads effect: a file an agent downloads goes on the person's shelf, and the person
//! gets one Update saying what was saved and from where.
//!
//! The browser already saved the file; this only records it (`services::handsoff::files`) so the
//! person can see and open it, and so it can be uploaded later with its origin on the card.

use crate::{
    api::mcp::dispatch::{ToolEffect, ToolEffectContext, extract_page_id},
    services::handsoff::{checks::site_name, files::format_bytes, store::site_of},
};
use browseros_core::PageId;
use browseros_mcp::ToolResult;
use futures_util::future::BoxFuture;
use serde_json::Value;

pub fn apply(context: ToolEffectContext<'_>) -> BoxFuture<'_, anyhow::Result<Option<ToolResult>>> {
    Box::pin(async move {
        let call = context.call;
        if context.cancelled || context.result.is_error || call.tool().name != "download" {
            return Ok(None);
        }
        let Some(structured) = context.result.structured_content.as_ref() else {
            return Ok(None);
        };
        let (Some(path), Some(name)) = (
            structured.get("path").and_then(Value::as_str),
            structured.get("filename").and_then(Value::as_str),
        ) else {
            return Ok(None);
        };
        let bytes = structured.get("bytes").and_then(Value::as_u64).unwrap_or(0);
        let site = match (call.browser_session.as_deref(), extract_page_id(call)) {
            (Some(browser), Some(page)) => browser
                .pages
                .get_info(PageId(page))
                .await
                .and_then(|info| site_of(&info.url)),
            _ => None,
        };
        let agent = call.identity.as_ref().map_or_else(
            || "agent".to_string(),
            |identity| identity.agent_label.clone(),
        );
        let handsoff = &call.state.handsoff;
        let file = handsoff
            .files
            .downloaded(path, name, bytes, site.clone(), &agent)
            .await;
        let session = call.session_id.to_string();
        handsoff
            .inbox
            .post_update(
                format!("file:{}", file.id),
                format!(
                    "Saved {name} from {}",
                    site.as_deref().map_or_else(|| "a page".into(), site_name)
                ),
                Some(format!("{} in your downloads.", format_bytes(bytes))),
                site,
                handsoff.errand_for_session(&session).await,
                &agent,
            )
            .await;
        Ok(None)
    })
}

const _: ToolEffect = apply;
