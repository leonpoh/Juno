//! Juno's "codes never reach the model" effect.
//!
//! Runs on every browser tool result before the agent (or the journal and audit observers) sees
//! it. One-time codes found in text, in the result's text blocks and its structured content, are
//! replaced with `[code hidden by Juno]` and handed to `services::handsoff::mail`, which keeps them
//! in memory for this agent session until `juno_code fill` types one into the site that sent it.
//! Screenshots are not read here: an image of a code still reaches the agent (see M4 masking).

use crate::{
    api::mcp::dispatch::{ToolEffect, ToolEffectContext, extract_page_id, result_page_id},
    services::handsoff::{
        mail::{FoundCode, mask},
        store::site_of,
    },
};
use browseros_core::PageId;
use browseros_mcp::ToolResult;
use futures_util::future::BoxFuture;
use rmcp::model::ContentBlock;
use serde_json::Value;

/// Masks codes in every string inside `value`, collecting what was cut out.
fn mask_value(value: &mut Value, found: &mut Vec<FoundCode>) {
    match value {
        Value::String(text) => {
            let (masked, mut codes) = mask(text);
            if !codes.is_empty() {
                *text = masked;
                found.append(&mut codes);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| mask_value(item, found)),
        Value::Object(map) => map.values_mut().for_each(|item| mask_value(item, found)),
        _ => {}
    }
}

pub fn apply(context: ToolEffectContext<'_>) -> BoxFuture<'_, anyhow::Result<Option<ToolResult>>> {
    Box::pin(async move {
        let call = context.call;
        if context.cancelled || call.tool().name.starts_with("juno_") {
            return Ok(None);
        }
        let mut found = Vec::new();
        let mut masked = context.result.clone();
        for block in &mut masked.content {
            if let Some(text) = block.as_text() {
                let (text, mut codes) = mask(&text.text);
                if !codes.is_empty() {
                    *block = ContentBlock::text(text);
                    found.append(&mut codes);
                }
            }
        }
        if let Some(structured) = masked.structured_content.as_mut() {
            mask_value(structured, &mut found);
        }
        if found.is_empty() {
            return Ok(None);
        }
        let page = result_page_id(context.result).or_else(|| extract_page_id(call));
        let read_on = match (call.browser_session.as_deref(), page) {
            (Some(browser), Some(page)) => browser
                .pages
                .get_info(PageId(page))
                .await
                .and_then(|info| site_of(&info.url)),
            _ => None,
        };
        call.state
            .handsoff
            .mail
            .hold(&call.session_id.to_string(), read_on, found)
            .await;
        masked.content.push(ContentBlock::text(
            "Juno: a one-time code here was hidden from you and kept. To use it, call juno_code fill with the page id of the site that asked for it.",
        ));
        Ok(Some(masked))
    })
}

const _: ToolEffect = apply;
