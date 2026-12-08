//! Juno's proof effect: after an irreversible step the gate let through, keep the page as proof.
//!
//! The gate registers the step it let through (`Proofs::expect`); this effect runs after the
//! call, reads the page in BrowserOS's isolated world, takes a screenshot that stays on the
//! computer, and records the proof (`services::handsoff::proof`). The person gets an Update with
//! the confirmation Juno saw, or a warning that it saw none; the agent's result says the same, so
//! it reports what really happened instead of assuming success.

use crate::{
    api::mcp::dispatch::{ToolEffect, ToolEffectContext, extract_page_id, result_page_id},
    services::handsoff::checks::site_name,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use browseros_core::{
    PageId, PageJs,
    screenshot::{ScreenshotCaptureOptions, ScreenshotFormat},
};
use browseros_mcp::ToolResult;
use futures_util::future::BoxFuture;
use serde_json::Value;
use std::time::Duration;

/// Time for a confirmation page or message to render after the click.
const SETTLE: Duration = Duration::from_millis(1500);

pub fn apply(context: ToolEffectContext<'_>) -> BoxFuture<'_, anyhow::Result<Option<ToolResult>>> {
    Box::pin(async move {
        let call = context.call;
        let Some(page) = extract_page_id(call).or_else(|| result_page_id(context.result)) else {
            return Ok(None);
        };
        let handsoff = &call.state.handsoff;
        let session = call.session_id.to_string();
        // Taken whatever happens, so a failed step never leaves a stale expectation behind.
        let Some(expected) = handsoff.proofs.take_expected(&session, page).await else {
            return Ok(None);
        };
        if context.cancelled || context.result.is_error {
            return Ok(None);
        }
        let Some(browser) = call.browser_session.as_deref() else {
            return Ok(None);
        };
        tokio::time::sleep(SETTLE).await;
        let info = browser.pages.get_info(PageId(page)).await;
        let (url, title) = info.map(|info| (info.url, info.title)).unwrap_or_default();
        let text = match browser.pages.get_session(PageId(page)).await {
            Ok(session) => PageJs::isolated(&session.session)
                .timeout(Duration::from_secs(5))
                .eval::<Value>("document.body ? document.body.innerText.slice(0, 200000) : ''")
                .await
                .ok()
                .and_then(|value| value.as_str().map(str::to_string))
                .unwrap_or_default(),
            Err(_) => String::new(),
        };
        let shot = browser
            .screenshot(
                PageId(page),
                ScreenshotCaptureOptions {
                    format: Some(ScreenshotFormat::Jpeg),
                    quality: Some(70),
                    ..ScreenshotCaptureOptions::default()
                },
            )
            .await
            .ok()
            .and_then(|capture| STANDARD.decode(capture.data).ok());
        let proof = handsoff
            .proofs
            .record(
                expected,
                &url,
                &title,
                &text,
                shot.as_deref().map(|bytes| (bytes, "jpg")),
            )
            .await;
        let where_ = proof
            .site
            .as_deref()
            .map_or_else(|| "a page".into(), site_name);
        let (headline, detail) = if proof.confirmed() {
            (
                format!("Done on {where_}, with proof"),
                proof.confirmation.join("\n"),
            )
        } else {
            (
                format!("Done on {where_}, but no confirmation seen"),
                "Juno didn't see a confirmation on the page afterwards. Check the proof in Activity before counting this as done.".to_string(),
            )
        };
        handsoff
            .inbox
            .post_update(
                format!("proof:{}", proof.id),
                headline,
                Some(detail),
                proof.site.clone(),
                proof.errand.clone(),
                &proof.agent,
            )
            .await;
        let note = if proof.confirmed() {
            format!(
                "Juno kept proof {} of this step. It saw: \"{}\".",
                proof.id,
                proof.confirmation.join(" / ")
            )
        } else {
            format!(
                "Juno kept proof {} of this step but saw no confirmation on the page. Look at the page and report what actually happened; don't assume it worked.",
                proof.id
            )
        };
        let mut annotated = context.result.clone();
        annotated
            .content
            .push(rmcp::model::ContentBlock::text(note));
        Ok(Some(annotated))
    })
}

const _: ToolEffect = apply;
