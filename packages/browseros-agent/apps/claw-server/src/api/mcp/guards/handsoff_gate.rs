//! Juno's consent gate, wired into dispatch and the script bridge.
//!
//! Builds a [`GateRequest`] from a live MCP tool call (or a primitive inside a `run` script),
//! reading the target element's role and name and the page's controls from the last snapshot,
//! and hands it to `services::handsoff::gate::evaluate`. See that module for the rules.

use crate::{
    api::mcp::{
        dispatch::{ToolCall, ToolGuard, extract_page_id},
        effects::handsoff_checks,
    },
    services::handsoff::{
        Handsoff,
        allow::LabelledValue,
        classify::{ActionInput, PageControl},
        files::{ProfileCv, format_bytes},
        gate::{GATE_WAIT, GATED_TOOLS, GateOutcome, GateRequest, evaluate},
    },
};
use browseros_core::{BrowserSession, PageId, Ref};
use browseros_mcp::ToolResult;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::time::Duration;

/// Clickable controls on the page, from the last snapshot: what an opaque call could press.
async fn page_controls(browser: &BrowserSession, page: u32) -> Vec<PageControl> {
    browser
        .observe(PageId(page))
        .await
        .last_refs()
        .await
        .entries_in_order()
        .into_iter()
        .filter(|entry| !entry.name.trim().is_empty())
        .map(|entry| PageControl {
            role: entry.role.clone(),
            name: entry.name.clone(),
        })
        .collect()
}

/// The control a ref names, and its node, so the inbox can point at it.
async fn ref_control(
    browser: &BrowserSession,
    page: u32,
    ref_id: &str,
) -> Option<(PageControl, i64)> {
    let refs = browser.observe(PageId(page)).await.last_refs().await;
    refs.get(&Ref(ref_id.to_string())).map(|entry| {
        (
            PageControl {
                role: entry.role.clone(),
                name: entry.name.clone(),
            },
            entry.backend_node_id,
        )
    })
}

/// Field names that must never appear with their value on a card.
fn masked(label: &str) -> bool {
    let label = label.to_ascii_lowercase();
    [
        "password",
        "passcode",
        "card",
        "cvv",
        "cvc",
        "security code",
        "one-time",
        "otp",
        "pin",
    ]
    .iter()
    .any(|word| label.contains(word))
}

/// Remembers values the agent fills, so the approval card for the submit can show them.
async fn note_fills(
    handsoff: &Handsoff,
    browser: &BrowserSession,
    page: u32,
    url: &str,
    fields: &[(String, String)],
) {
    for (ref_id, value) in fields {
        let label = ref_control(browser, page, ref_id)
            .await
            .map(|(control, _)| control.name)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| ref_id.clone());
        let value = if masked(&label) {
            "••••".to_string()
        } else {
            value.clone()
        };
        handsoff.note_fill(page, url, label, value).await;
    }
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

/// Juno's rule for upstream's `payment_cards` tool: agents list cards, never add or type one, and
/// fill a saved card only inside a payment the person approved. See `payments::wallet_guard`.
async fn wallet(call: &ToolCall, args: &Value, page: Option<u32>) -> Result<(), String> {
    let site = match (
        call.page_snapshot.as_ref(),
        call.browser_session.as_deref(),
        page,
    ) {
        (Some(info), _, _) => crate::services::handsoff::store::site_of(&info.url),
        (None, Some(browser), Some(page)) => browser
            .pages
            .get_info(PageId(page))
            .await
            .and_then(|info| crate::services::handsoff::store::site_of(&info.url)),
        _ => None,
    };
    call.state
        .handsoff
        .payments
        .wallet_guard(args, call.session_id.as_str(), site.as_deref())
        .await
}

/// Checks an `upload` call's files against the person's shelf (see `services::handsoff::files`)
/// and returns the lines its approval card shows.
pub(crate) async fn upload_preview(
    call: &ToolCall,
    args: &Value,
) -> Result<Vec<LabelledValue>, String> {
    let mut paths: Vec<String> = args
        .get("files")
        .and_then(Value::as_array)
        .map(|files| {
            files
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if let Some(file) = str_arg(args, "file") {
        paths.push(file.to_string());
    }
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let handsoff = &call.state.handsoff;
    let cvs: Vec<ProfileCv> = handsoff
        .profile
        .vault()
        .await
        .profile
        .cvs
        .into_iter()
        .map(|cv| ProfileCv {
            name: cv.name,
            path: cv.path,
            text: cv.text,
        })
        .collect();
    let previews = handsoff.files.check_upload(&paths, &cvs).await?;
    let mut values = Vec::new();
    for preview in previews {
        values.push(LabelledValue {
            label: "File".into(),
            value: format!(
                "{} ({}, {})",
                preview.name,
                preview.kind,
                format_bytes(preview.bytes)
            ),
        });
        if let Some(site) = preview.from_site {
            values.push(LabelledValue {
                label: "Downloaded from".into(),
                value: site,
            });
        }
        if !preview.preview.is_empty() {
            values.push(LabelledValue {
                label: "Starts with".into(),
                value: format!("\"{}\"", preview.preview),
            });
        }
    }
    Ok(values)
}

/// The dispatch guard. Builds a [`GateRequest`] from an MCP tool call and maps the outcome to the
/// agent's result: a refusal is an error, a hold is a normal result carrying the request id.
pub fn guard(call: &ToolCall) -> BoxFuture<'_, Option<ToolResult>> {
    Box::pin(async move {
        let tool = call.tool().name;
        if tool == "payment_cards" {
            return wallet(call, &call.raw_args, extract_page_id(call))
                .await
                .err()
                .map(ToolResult::error);
        }
        if !GATED_TOOLS.contains(&tool) {
            return None;
        }
        let args = &call.raw_args;
        // `tabs` only changes a page when it opens one at an address.
        if tool == "tabs" && str_arg(args, "url").is_none() {
            return None;
        }
        let handsoff = &call.state.handsoff;
        let page = extract_page_id(call);
        // A page waiting on a check holds every change to it until the person clears the check.
        if let Some(page) = page
            && let Some(waiting) = handsoff_checks::hold_while_waiting(call, page, GATE_WAIT).await
        {
            return Some(waiting);
        }
        let info = call.page_snapshot.as_ref();
        let url = info.map(|info| info.url.clone());
        let browser = call.browser_session.as_deref();
        let mut input = ActionInput {
            tool: tool.to_string(),
            act_kind: str_arg(args, "kind").map(str::to_string),
            key: str_arg(args, "key").map(str::to_string),
            ..ActionInput::default()
        };
        let mut target_node = None;
        if let (Some(browser), Some(page)) = (browser, page) {
            if let Some(ref_id) = str_arg(args, "ref")
                && let Some((control, node)) = ref_control(browser, page, ref_id).await
            {
                input.target = Some(control);
                target_node = Some(node);
            }
            if tool == "evaluate_in_page" {
                input.script = Some(args.to_string());
            }
            let opaque = matches!(tool, "evaluate_in_page")
                || matches!(
                    input.act_kind.as_deref(),
                    Some("press" | "click_at" | "type_at")
                )
                || input.target.is_none();
            if opaque {
                input.page_controls = page_controls(browser, page).await;
            }
            // Fill values are remembered for the card, whatever the rules say about filling.
            if input.act_kind.as_deref() == Some("fill")
                && let Some(url) = url.as_deref()
            {
                let mut fields = Vec::new();
                if let (Some(r), Some(v)) = (str_arg(args, "ref"), str_arg(args, "value")) {
                    fields.push((r.to_string(), v.to_string()));
                }
                if let Some(list) = args.get("fields").and_then(Value::as_array) {
                    for field in list {
                        if let (Some(r), Some(v)) = (str_arg(field, "ref"), str_arg(field, "value"))
                        {
                            fields.push((r.to_string(), v.to_string()));
                        }
                    }
                }
                note_fills(handsoff, browser, page, url, &fields).await;
            }
        }
        // Uploads: only the person's files in Juno, and the card shows which file and how it
        // starts. Clearing a file chooser (files: []) sends nothing.
        let mut card_values = Vec::new();
        if tool == "upload" {
            match upload_preview(call, args).await {
                Ok(values) => card_values = values,
                Err(reason) => return Some(ToolResult::error(reason)),
            }
        }
        let identity = call.identity.as_ref();
        let request = GateRequest {
            session: call.session_id.to_string(),
            agent: identity.map_or_else(|| "agent".to_string(), |id| id.agent_label.clone()),
            input,
            page,
            url,
            target_url: str_arg(args, "url").map(str::to_string),
            title: info.map(|info| info.title.clone()),
            tab_id: info.map(|info| info.tab_id.0),
            target_node,
            call_key: format!("{tool}:{args}"),
            card_values,
        };
        match evaluate(handsoff, request, GATE_WAIT).await {
            GateOutcome::Proceed => None,
            GateOutcome::Refuse(message) => Some(ToolResult::error(message)),
            GateOutcome::Hold { item_id, message } => Some(ToolResult::text(
                message,
                Some(json!({"status": "awaiting_approval", "requestId": item_id})),
            )),
        }
    })
}

const _: ToolGuard = guard;

/// The same gate for one primitive inside a `run` script. A held primitive throws in the script
/// (scripts cannot pause mid-way); the message tells the agent to re-run once approved, and the
/// re-run's identical primitive finds the approval.
pub async fn gate_primitive(
    call: &ToolCall,
    method: &str,
    args: &[Value],
    page: Option<u32>,
) -> Result<(), String> {
    if method == "tool:payment_cards" {
        let empty = Value::Null;
        let tool_args = args.iter().find(|arg| arg.is_object()).unwrap_or(&empty);
        return wallet(call, tool_args, page).await;
    }
    let handsoff = &call.state.handsoff;
    let browser = call.browser_session.as_deref();
    let mut input = ActionInput {
        tool: method.to_string(),
        ..ActionInput::default()
    };
    let mut target_url = None;
    let mut target_node = None;
    // Tool primitives (`tool:act`) carry their arguments as an object.
    let tool_args = args.iter().find(|arg| arg.is_object());
    match method {
        "input.click" | "input.fill" | "input.selectOption" | "input.hover" => {
            input.act_kind = Some(method.trim_start_matches("input.").to_string());
            if input.act_kind.as_deref() == Some("selectOption") {
                input.act_kind = Some("select".into());
            }
            if let (Some(browser), Some(page), Some(ref_id)) =
                (browser, page, args.get(1).and_then(Value::as_str))
                && let Some((control, node)) = ref_control(browser, page, ref_id).await
            {
                input.target = Some(control);
                target_node = Some(node);
            }
        }
        "input.press" => {
            input.act_kind = Some("press".into());
            input.key = args.get(1).and_then(Value::as_str).map(str::to_string);
        }
        "input.type" | "input.insertText" => input.act_kind = Some("type".into()),
        "nav.goto" => target_url = args.get(1).and_then(Value::as_str).map(str::to_string),
        _ => {
            if let Some(tool_args) = tool_args {
                input.act_kind = str_arg(tool_args, "kind").map(str::to_string);
                input.key = str_arg(tool_args, "key").map(str::to_string);
                target_url = str_arg(tool_args, "url").map(str::to_string);
                if let (Some(browser), Some(page), Some(ref_id)) =
                    (browser, page, str_arg(tool_args, "ref"))
                    && let Some((control, node)) = ref_control(browser, page, ref_id).await
                {
                    input.target = Some(control);
                    target_node = Some(node);
                }
                if method == "tool:evaluate_in_page" {
                    input.script = Some(tool_args.to_string());
                }
            }
            if method == "cdp:Runtime.evaluate" || method == "cdp:Runtime.callFunctionOn" {
                input.script = Some(Value::Array(args.to_vec()).to_string());
            }
        }
    }
    // Only page-changing primitives are gated; reads pass straight through.
    let reads = method.starts_with("observe.")
        || method.starts_with("pages.")
        || matches!(
            method,
            "tool:snapshot"
                | "tool:read"
                | "tool:grep"
                | "tool:screenshot"
                | "tool:wait"
                | "tool:diff"
        );
    if reads {
        return Ok(());
    }
    let info = match (browser, page) {
        (Some(browser), Some(page)) => browser.pages.get_info(PageId(page)).await,
        _ => None,
    };
    if let (Some(browser), Some(page)) = (browser, page)
        && input.target.is_none()
    {
        input.page_controls = page_controls(browser, page).await;
    }
    // Raw CDP that changes the browser's own settings is the person's (juno_settings asks them),
    // and a raw new tab is checked like any navigation.
    if matches!(
        method,
        "cdp:Browser.setPermission"
            | "cdp:Browser.grantPermissions"
            | "cdp:Browser.resetPermissions"
            | "cdp:Browser.setDownloadBehavior"
            | "cdp:Page.setDownloadBehavior"
    ) {
        return Err("Not allowed: browser settings change only with the person's OK. Ask with juno_settings request.".into());
    }
    if method == "cdp:Target.createTarget" {
        target_url = args
            .iter()
            .find_map(|arg| arg.get("url").and_then(Value::as_str))
            .map(str::to_string);
    }
    // A script's upload (the tool, or raw CDP) meets the same file check as the upload tool.
    let mut card_values = Vec::new();
    let upload_args = if method == "tool:upload" {
        tool_args.cloned()
    } else if method.starts_with("cdp:DOM.setFileInputFiles") {
        args.iter().find(|arg| arg.get("files").is_some()).cloned()
    } else {
        None
    };
    if let Some(upload_args) = upload_args {
        card_values = upload_preview(call, &upload_args).await?;
    }
    let identity = call.identity.as_ref();
    let request = GateRequest {
        session: call.session_id.to_string(),
        agent: identity.map_or_else(|| "agent".to_string(), |id| id.agent_label.clone()),
        input,
        page,
        url: info.as_ref().map(|info| info.url.clone()),
        target_url,
        title: info.as_ref().map(|info| info.title.clone()),
        tab_id: info.as_ref().map(|info| info.tab_id.0),
        target_node,
        call_key: format!("{method}:{}", Value::Array(args.to_vec())),
        card_values,
    };
    match evaluate(handsoff, request, Duration::ZERO).await {
        GateOutcome::Proceed => Ok(()),
        GateOutcome::Refuse(message) => Err(message),
        GateOutcome::Hold { message, .. } => Err(format!(
            "{message} This step was inside a script: once approved, run the same script again."
        )),
    }
}
