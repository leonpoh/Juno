//! `juno_page_tools` and `juno_use_tool`: the agent's side of page tools.
//!
//! `juno_page_tools` reads the live page (in BrowserOS's isolated world) and returns its forms as
//! named, typed tools, with saved recipes for the site verified and laid over. `juno_use_tool`
//! rebuilds the same map from the live page, so it never fills from a stale one, passes the fill
//! through the consent gate (a "never fill on this site" rule still holds), sets each value with
//! the widget handlers and reads it back. Pressing the page's submit button stays with `act`, so
//! submissions always meet the approval rules.

use super::{
    Handsoff,
    classify::ActionInput,
    gate::{self, GateOutcome, GateRequest},
    page_tools::{
        Extracted, PageTool, RawField, RecipeField, build_tools, extract_script, fill_script,
        resolve,
    },
    store::site_of,
    tools::{error, schema, str_arg, text},
};
use browseros_core::{BrowserView, PageId, PageJs};
use rmcp::model::{CallToolResult, Tool, ToolAnnotations};
use serde_json::{Value, json};
use std::time::Duration;

pub const PAGE_TOOLS_TOOL: &str = "juno_page_tools";
pub const USE_TOOL_TOOL: &str = "juno_use_tool";

const PAGE_TOOLS_DESCRIPTION: &str = "The page's forms as short, typed tools: each with named fields (label, kind, required, options, current value) and, where Juno recognises the question, the profile field that answers it (fill those from juno_profile). Much smaller than a snapshot; use it before filling any form, then juno_use_tool. Secret fields (passwords, codes, cards) are listed but never filled. File fields need the upload tool. action \"save_recipe\" saves a mapping for a messy page (tool name plus fields by their label, no values) so the next visit gets it directly.";
const USE_TOOL_DESCRIPTION: &str = "Fill one of the page's tools from juno_page_tools: `args` maps field names to values (option text for choices, true/false for checkboxes, YYYY-MM-DD for dates). Each value is set on the real element and read back; results say ok, the value now on the page, or what went wrong (then use act on that field). Never submits: press the form's button with act afterwards, which asks the person when the rules say so.";

#[must_use]
pub fn definitions() -> Vec<Tool> {
    vec![
        Tool::new(
            PAGE_TOOLS_TOOL,
            PAGE_TOOLS_DESCRIPTION,
            schema(json!({
                "type": "object",
                "properties": {
                    "page": {"type": "integer", "minimum": 1},
                    "action": {"type": "string", "enum": ["list", "save_recipe"], "description": "Default list."},
                    "tool": {"type": "string", "description": "save_recipe: the tool's name, e.g. \"basic_details\"."},
                    "description": {"type": "string"},
                    "fields": {"type": "array", "items": {"type": "object", "properties": {
                        "arg": {"type": "string"}, "label": {"type": "string"}, "profile": {"type": "string"}
                    }, "required": ["arg", "label"]}}
                },
                "required": ["page"]
            })),
        )
        .with_annotations(
            ToolAnnotations::with_title("Page tools")
                .read_only(true)
                .destructive(false)
                .idempotent(true),
        ),
        Tool::new(
            USE_TOOL_TOOL,
            USE_TOOL_DESCRIPTION,
            schema(json!({
                "type": "object",
                "properties": {
                    "page": {"type": "integer", "minimum": 1},
                    "tool": {"type": "string"},
                    "args": {"type": "object"}
                },
                "required": ["page", "tool", "args"]
            })),
        )
        .with_annotations(
            ToolAnnotations::with_title("Use a page tool")
                .read_only(false)
                .destructive(false)
                .idempotent(true),
        ),
    ]
}

/// Reads the live page and builds its tools, recipes included.
async fn read_page(
    handsoff: &Handsoff,
    browser: &BrowserView,
    page: u32,
) -> Result<(Extracted, String, Vec<PageTool>, Vec<Value>), String> {
    let session = browser
        .page_session(PageId(page))
        .await
        .map_err(|failure| format!("page {page} is not available ({failure})"))?;
    let extracted: Extracted = PageJs::isolated(&session.session)
        .timeout(Duration::from_secs(10))
        .eval(&extract_script())
        .await
        .map_err(|failure| format!("could not read the page's forms ({failure})"))?;
    let site = site_of(&extracted.url).unwrap_or_default();
    let mut tools = build_tools(&extracted, &site);
    let live: Vec<RawField> = extracted
        .forms
        .iter()
        .flat_map(|form| form.fields.iter().cloned())
        .collect();
    let (recipe_tools, checks) = handsoff.recipes.overlay(&site, &extracted.url, &live).await;
    // A recipe is the agent's earlier, better mapping for this page: list it first.
    let mut all = recipe_tools;
    all.append(&mut tools);
    let checks = checks
        .into_iter()
        .map(|(tool, check)| json!({"tool": tool, "check": check}))
        .collect();
    Ok((extracted, site, all, checks))
}

fn page_arg(args: &Value) -> Option<u32> {
    args.get("page")
        .and_then(Value::as_u64)
        .and_then(|page| u32::try_from(page).ok())
}

pub async fn call(
    handsoff: &Handsoff,
    session: &str,
    agent: &str,
    name: &str,
    args: &Value,
    browser: Option<&BrowserView>,
) -> CallToolResult {
    let Some(page) = page_arg(args) else {
        return error(format!(
            "{name}: \"page\" is required (a page id from tabs)."
        ));
    };
    let Some(browser) = browser else {
        return error(format!("{name}: the browser is not connected."));
    };
    let (extracted, site, tools, checks) = match read_page(handsoff, browser, page).await {
        Ok(read) => read,
        Err(message) => return error(format!("{name}: {message}")),
    };
    if name == PAGE_TOOLS_TOOL {
        if str_arg(args, "action").as_deref() == Some("save_recipe") {
            return save_recipe(handsoff, &extracted, &site, args).await;
        }
        let secrets: Vec<&str> = tools
            .iter()
            .flat_map(|tool| tool.fields.iter())
            .filter(|field| field.kind == "secret")
            .map(|field| field.label.as_str())
            .collect();
        return text(
            json!({
                "page": page,
                "url": extracted.url,
                "title": extracted.title,
                "tools": tools,
                "recipes": checks,
                "secretFields": secrets,
            }),
            if tools.is_empty() {
                "No form fields on this page. Use snapshot and act, or navigate to the form."
            } else {
                "Fill with juno_use_tool. Get the person's facts from juno_profile (fields named in `profile`); never invent them. Press `submit` with act when done."
            },
        );
    }
    use_tool(
        handsoff, session, agent, page, &extracted, &site, &tools, args, browser,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn use_tool(
    handsoff: &Handsoff,
    session: &str,
    agent: &str,
    page: u32,
    extracted: &Extracted,
    site: &str,
    tools: &[PageTool],
    args: &Value,
    browser: &BrowserView,
) -> CallToolResult {
    let Some(tool_name) = str_arg(args, "tool") else {
        return error("juno_use_tool: \"tool\" is required.");
    };
    let Some(tool) = tools.iter().find(|tool| tool.name == tool_name) else {
        let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
        return error(format!(
            "juno_use_tool: no tool \"{tool_name}\" on this page now. Tools here: {}. Call juno_page_tools again if the page changed.",
            names.join(", ")
        ));
    };
    let empty = serde_json::Map::new();
    let values = args
        .get("args")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let (fills, problems) = resolve(tool, values);
    if fills.is_empty() {
        return error(format!(
            "juno_use_tool: nothing to fill. {}",
            problems.join(" ")
        ));
    }
    // Filling goes through the same gate as act's fill, so the person's rules for this site
    // (and paused or stopped errands) apply.
    let request = GateRequest {
        session: session.to_string(),
        agent: agent.to_string(),
        input: ActionInput {
            tool: "act".into(),
            act_kind: Some("fill".into()),
            ..ActionInput::default()
        },
        page: Some(page),
        url: Some(extracted.url.clone()),
        title: Some(extracted.title.clone()),
        call_key: format!("juno_use_tool:{tool_name}"),
        ..GateRequest::default()
    };
    match gate::evaluate(handsoff, request, Duration::from_secs(20)).await {
        GateOutcome::Proceed => {}
        GateOutcome::Refuse(message) => return error(message),
        GateOutcome::Hold { message, .. } => return error(message),
    }
    let session_page = match browser.page_session(PageId(page)).await {
        Ok(session) => session,
        Err(failure) => {
            return error(format!(
                "juno_use_tool: page {page} is not available ({failure})"
            ));
        }
    };
    let results: Vec<Value> = match PageJs::isolated(&session_page.session)
        .user_gesture()
        .timeout(Duration::from_secs(30))
        .eval(&fill_script(&fills))
        .await
    {
        Ok(results) => results,
        Err(failure) => return error(format!("juno_use_tool: filling failed ({failure})")),
    };
    // Remember what was filled so an approval card for this page's submit shows the values.
    for (fill, result) in fills.iter().zip(&results) {
        if result.get("ok").and_then(Value::as_bool) == Some(true) {
            let label = tool
                .fields
                .iter()
                .find(|field| field.arg == fill.arg)
                .map_or_else(|| fill.arg.clone(), |field| field.label.clone());
            let value = match &fill.value {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            handsoff.note_fill(page, &extracted.url, label, value).await;
        }
    }
    if tool.source == "recipe" {
        handsoff.recipes.used(site, &tool.name).await;
    }
    let failed = results
        .iter()
        .filter(|result| result.get("ok").and_then(Value::as_bool) != Some(true))
        .count();
    let missing_required: Vec<&str> = tool
        .fields
        .iter()
        .filter(|field| {
            field.required && field.current.is_none() && !values.contains_key(&field.arg)
        })
        .map(|field| field.arg.as_str())
        .collect();
    text(
        json!({
            "tool": tool.name,
            "filled": results.len() - failed,
            "failed": failed,
            "results": results,
            "problems": problems,
            "requiredStillEmpty": missing_required,
            "submit": tool.submit,
        }),
        if failed == 0 && missing_required.is_empty() {
            "All values set and read back. Check the page, then press the submit button with act."
        } else {
            "Some fields need attention: fix them with act (snapshot first), or ask the person with juno_profile/juno_ask for missing facts."
        },
    )
}

async fn save_recipe(
    handsoff: &Handsoff,
    extracted: &Extracted,
    site: &str,
    args: &Value,
) -> CallToolResult {
    let Some(tool) = str_arg(args, "tool") else {
        return error("juno_page_tools save_recipe: \"tool\" is required.");
    };
    let fields: Vec<RecipeField> = args
        .get("fields")
        .and_then(Value::as_array)
        .map(|fields| {
            fields
                .iter()
                .filter_map(|field| {
                    Some(RecipeField {
                        arg: str_arg(field, "arg")?,
                        label: str_arg(field, "label")?,
                        locator: String::new(),
                        profile: str_arg(field, "profile"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let live: Vec<RawField> = extracted
        .forms
        .iter()
        .flat_map(|form| form.fields.iter().cloned())
        .collect();
    match handsoff
        .recipes
        .save_recipe(
            site,
            &extracted.url,
            &tool,
            &str_arg(args, "description").unwrap_or_default(),
            fields,
            &live,
        )
        .await
    {
        Ok(recipe) => text(
            json!({"saved": recipe.tool, "site": recipe.site, "path": recipe.path, "fields": recipe.fields.len()}),
            "Recipe saved. juno_page_tools lists it first on this site from now on, checked against the live page each time.",
        ),
        Err(message) => error(format!("juno_page_tools save_recipe: {message}")),
    }
}
