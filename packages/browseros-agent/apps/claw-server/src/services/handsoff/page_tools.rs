//! Page tools: forms become short, typed tools an agent can call by name (docs/handsoff/PAGE_TOOLS.md).
//!
//! ```text
//!  page_tools.js (isolated world)          this module                      juno_page_tools / juno_use_tool
//!  __juno.extract() ─► forms+fields ─► build_tools(): name each form, ─► { tools: [{name, fields:[{arg,
//!                                        type each arg, add profile       label, kind, required, options,
//!                                        hints, overlay saved recipes      profile}]}], submit, secrets }
//!  __juno.fill(fields) ◄─ resolve(tool, args) ◄──────────────────────────── use_tool(page, tool, args)
//!        └─ set, fire events, read back ─► per-field ok / readBack / problem
//! ```
//!
//! The tool view is a map, not a replacement: every value is set on the real element and read
//! back. Tools are rebuilt from the live page on every call, so a stale map can't fill the wrong
//! field. Submitting is never part of a tool: the agent presses the page's own button with `act`,
//! which goes through the consent gate. Recipes keep only labels, locators and profile hints for
//! a site, never personal data, and are verified against the live page before use.

use super::{
    checks::site_name,
    store::{JsonStore, now_ms, site_matches},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use tokio::sync::Mutex;

/// The DOM half, run in BrowserOS's isolated world.
pub const PAGE_JS: &str = include_str!("page_tools.js");
const RECIPES_FILE: &str = "recipes.json";

#[must_use]
pub fn extract_script() -> String {
    format!("{PAGE_JS}\n__juno.extract()")
}

/// The fill script for resolved fields. Values travel as a JSON literal inside the script.
#[must_use]
pub fn fill_script(fields: &[FillField]) -> String {
    let json = serde_json::to_string(fields).unwrap_or_else(|_| "[]".into());
    format!("{PAGE_JS}\n__juno.fill({json})")
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Extracted {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub forms: Vec<RawForm>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct RawForm {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub webmcp: Option<WebMcp>,
    #[serde(default)]
    pub submit: String,
    #[serde(default)]
    pub fields: Vec<RawField>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct WebMcp {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct RawField {
    #[serde(default)]
    pub label: String,
    pub kind: String,
    pub locator: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accept: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolField {
    pub arg: String,
    pub label: String,
    pub kind: String,
    pub required: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// The profile field that answers it, when Juno recognises the question.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip)]
    pub locator: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageTool {
    pub name: String,
    pub description: String,
    /// "webmcp", "recipe", "ats" or "form".
    pub source: String,
    pub fields: Vec<ToolField>,
    /// The page's own button to press (with `act`) after filling, if it has one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub submit: String,
}

/// One field to fill, as the fill script takes it.
#[derive(Clone, Debug, Serialize)]
pub struct FillField {
    pub arg: String,
    pub kind: String,
    pub locator: String,
    pub value: Value,
}

/// Lowercase snake_case, ASCII, at most a few words: "First Name *" -> "first_name".
#[must_use]
pub fn arg_name(label: &str) -> String {
    let words: Vec<String> = label
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(6)
        .map(str::to_string)
        .collect();
    if words.is_empty() {
        "field".into()
    } else {
        words.join("_")
    }
}

/// The profile field a question asks for, from the label (any site) and, on known applicant
/// tracking systems, the field's own id.
#[must_use]
pub fn profile_hint(label: &str, locator: &str, kind: &str) -> Option<&'static str> {
    let l = label.to_lowercase();
    let loc = locator.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| l.contains(needle));
    let at = |needles: &[&str]| needles.iter().any(|needle| loc.contains(needle));
    if kind == "file" {
        if has(&["resume", "résumé", "cv"]) || at(&["resume"]) {
            return Some("cvs");
        }
        return None;
    }
    // Ids first: Greenhouse (first_name), Lever (name="name", urls[...]), Workday
    // (data-automation-id), Ashby (_systemfield_*).
    if at(&["first_name", "firstname", "legalnamesection_firstname"]) {
        return Some("firstName");
    }
    if at(&["last_name", "lastname", "legalnamesection_lastname"]) {
        return Some("lastName");
    }
    if at(&["urls[linkedin", "linkedin"]) {
        return Some("linkedin");
    }
    if at(&["urls[github", "github"]) {
        return Some("github");
    }
    if at(&["_systemfield_name", "[name=\"name\"]"]) {
        return Some("fullName");
    }
    if at(&["_systemfield_email"]) {
        return Some("email");
    }
    if has(&["first name", "given name", "forename"]) {
        return Some("firstName");
    }
    if has(&["last name", "family name", "surname"]) {
        return Some("lastName");
    }
    if has(&["preferred name"]) {
        return Some("preferredName");
    }
    if has(&["full name", "legal name"]) || l.trim_end_matches(['*', ' ']) == "name" {
        return Some("fullName");
    }
    if has(&["e-mail", "email"]) {
        return Some("email");
    }
    if has(&["phone", "mobile", "telephone"]) {
        return Some("phone");
    }
    if has(&["linkedin"]) {
        return Some("linkedin");
    }
    if has(&["github"]) {
        return Some("github");
    }
    if has(&["portfolio", "website", "personal site"]) {
        return Some("portfolio");
    }
    if has(&["notice period", "start date", "earliest start"]) {
        return Some("noticePeriod");
    }
    if has(&["salary", "compensation", "pay expectation"]) {
        return Some("salaryExpectation");
    }
    if has(&[
        "authori",
        "right to work",
        "work permit",
        "visa",
        "sponsorship",
    ]) {
        return Some("rightToWork");
    }
    if has(&[
        "current location",
        "city",
        "where are you based",
        "location",
    ]) {
        return Some("location");
    }
    if has(&["address"]) {
        return Some("address");
    }
    None
}

fn hint_for(kind: &str) -> Option<String> {
    match kind {
        "secret" => Some("Never fill: credentials tool or the person".into()),
        "file" => Some("Use the upload tool with a file the person allowed".into()),
        "search_choice" => {
            Some("Type-ahead: give the option text; Juno picks the suggestion".into())
        }
        "date" => Some("YYYY-MM-DD".into()),
        _ => None,
    }
}

fn to_tool_fields(raw: &[RawField]) -> Vec<ToolField> {
    let mut used = HashSet::new();
    raw.iter()
        .map(|field| {
            let base = arg_name(&field.label);
            let mut arg = base.clone();
            let mut n = 2;
            while !used.insert(arg.clone()) {
                arg = format!("{base}_{n}");
                n += 1;
            }
            ToolField {
                arg,
                label: field.label.clone(),
                kind: field.kind.clone(),
                required: field.required,
                options: field.options.clone(),
                profile: profile_hint(&field.label, &field.locator, &field.kind)
                    .map(str::to_string),
                current: field.value.clone(),
                hint: hint_for(&field.kind),
                locator: field.locator.clone(),
            }
        })
        .collect()
}

/// Names a form's tool: its WebMCP name, its heading, its button, or the page.
fn tool_name(form: &RawForm, title: &str, used: &mut HashSet<String>) -> String {
    let source = form
        .webmcp
        .as_ref()
        .map(|webmcp| webmcp.name.clone())
        .filter(|name| !name.is_empty())
        .or_else(|| (!form.name.is_empty()).then(|| form.name.clone()))
        .or_else(|| (!form.submit.is_empty()).then(|| format!("{} form", form.submit)))
        .unwrap_or_else(|| {
            if title.is_empty() {
                "page fields".into()
            } else {
                format!("{title} fields")
            }
        });
    let base = arg_name(&source);
    let mut name = base.clone();
    let mut n = 2;
    while !used.insert(name.clone()) {
        name = format!("{base}_{n}");
        n += 1;
    }
    name
}

/// Builds the page's tools from what the script found, with recipes for the site laid over.
#[must_use]
pub fn build_tools(extracted: &Extracted, site: &str) -> Vec<PageTool> {
    let ats = site_name(site);
    let known_ats = matches!(
        ats.as_str(),
        "Workday"
            | "Greenhouse"
            | "Lever"
            | "Ashby"
            | "iCIMS"
            | "SmartRecruiters"
            | "SuccessFactors"
    );
    let mut used = HashSet::new();
    extracted
        .forms
        .iter()
        .map(|form| {
            let name = tool_name(form, &extracted.title, &mut used);
            let fields = to_tool_fields(&form.fields);
            let source = if form.webmcp.is_some() {
                "webmcp"
            } else if known_ats {
                "ats"
            } else {
                "form"
            };
            let description = form
                .webmcp
                .as_ref()
                .map(|webmcp| webmcp.description.clone())
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| {
                    let required = fields.iter().filter(|field| field.required).count();
                    let prefix = if known_ats {
                        format!("{ats} form")
                    } else {
                        "Form".into()
                    };
                    format!("{prefix}: {} fields, {required} required", fields.len())
                });
            PageTool {
                name,
                description,
                source: source.into(),
                fields,
                submit: form.submit.clone(),
            }
        })
        .collect()
}

/// Turns the agent's `{arg: value}` into fill instructions for one tool, in page order. Unknown
/// args and secret fields are reported, not guessed at.
pub fn resolve(
    tool: &PageTool,
    args: &serde_json::Map<String, Value>,
) -> (Vec<FillField>, Vec<String>) {
    let mut fills = Vec::new();
    let mut problems = Vec::new();
    for (arg, _) in args {
        if !tool.fields.iter().any(|field| &field.arg == arg) {
            problems.push(format!("{arg}: no such field in {}", tool.name));
        }
    }
    for field in &tool.fields {
        let Some(value) = args.get(&field.arg) else {
            continue;
        };
        if field.kind == "secret" {
            problems.push(format!(
                "{}: secret field, not filled. Use the credentials tool or juno_accounts password.",
                field.arg
            ));
            continue;
        }
        fills.push(FillField {
            arg: field.arg.clone(),
            kind: field.kind.clone(),
            locator: field.locator.clone(),
            value: value.clone(),
        });
    }
    (fills, problems)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecipeField {
    pub arg: String,
    pub label: String,
    #[serde(default)]
    pub locator: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

/// A saved mapping for a messy page on one site: which live fields make up a named tool.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recipe {
    pub id: String,
    pub site: String,
    /// The first path segment the recipe was made on ("/apply"); empty for the whole site.
    #[serde(default)]
    pub path: String,
    pub tool: String,
    #[serde(default)]
    pub description: String,
    pub fields: Vec<RecipeField>,
    pub created_ms: i64,
    #[serde(default)]
    pub verified_ms: i64,
    #[serde(default)]
    pub uses: u32,
    #[serde(default)]
    pub repairs: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecipeCheck {
    /// Every field is on the live page where the recipe says.
    Verified,
    /// Some fields moved (found by label) or vanished; the recipe was updated.
    Repaired,
    /// Too little of it matched: discarded.
    Discarded,
}

fn first_segment(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|url| {
            url.path_segments()
                .and_then(|mut segments| segments.next().map(str::to_string))
        })
        .filter(|segment| !segment.is_empty())
        .map(|segment| format!("/{segment}"))
        .unwrap_or_default()
}

/// Checks a recipe against the live fields and repairs locators by label.
#[must_use]
pub fn verify(recipe: &Recipe, live: &[RawField]) -> (RecipeCheck, Vec<RecipeField>) {
    let norm = |s: &str| {
        s.to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut kept = Vec::new();
    let mut moved = false;
    for field in &recipe.fields {
        if let Some(found) = live.iter().find(|live| live.locator == field.locator) {
            let mut field = field.clone();
            if norm(&found.label) != norm(&field.label) && !found.label.is_empty() {
                field.label = found.label.clone();
                moved = true;
            }
            kept.push(field);
        } else if let Some(found) = live
            .iter()
            .find(|live| norm(&live.label) == norm(&field.label))
        {
            let mut field = field.clone();
            field.locator = found.locator.clone();
            moved = true;
            kept.push(field);
        } else {
            moved = true;
        }
    }
    let check = if kept.len() * 2 < recipe.fields.len().max(1) {
        RecipeCheck::Discarded
    } else if moved {
        RecipeCheck::Repaired
    } else {
        RecipeCheck::Verified
    };
    (check, kept)
}

pub struct Recipes {
    store: JsonStore,
    state: Mutex<BTreeMap<String, Recipe>>,
}

impl Recipes {
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let state = store
            .load::<BTreeMap<String, Recipe>>(RECIPES_FILE)
            .ok()
            .flatten()
            .unwrap_or_default();
        Self {
            store,
            state: Mutex::new(state),
        }
    }

    fn save(&self, state: &BTreeMap<String, Recipe>) {
        if let Err(error) = self.store.save(RECIPES_FILE, state) {
            tracing::warn!(%error, "could not save page recipes");
        }
    }

    pub async fn list(&self) -> Vec<Recipe> {
        self.state.lock().await.values().cloned().collect()
    }

    /// Saves a recipe the agent proposed, keeping only fields that exist on the live page. No
    /// values are stored, only labels, locators and profile hints.
    pub async fn save_recipe(
        &self,
        site: &str,
        url: &str,
        tool: &str,
        description: &str,
        fields: Vec<RecipeField>,
        live: &[RawField],
    ) -> Result<Recipe, String> {
        let norm = |s: &str| {
            s.to_lowercase()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut checked = Vec::new();
        for mut field in fields {
            let found = live
                .iter()
                .find(|live| !field.locator.is_empty() && live.locator == field.locator)
                .or_else(|| {
                    live.iter()
                        .find(|live| norm(&live.label) == norm(&field.label))
                });
            match found {
                Some(found) => {
                    field.locator = found.locator.clone();
                    field.label = found.label.clone();
                    if found.kind == "secret" {
                        return Err(format!("{}: secret fields can't be in a recipe", field.arg));
                    }
                    field.arg = arg_name(&field.arg);
                    checked.push(field);
                }
                None => {
                    return Err(format!(
                        "{}: no field labelled \"{}\" on the page",
                        field.arg, field.label
                    ));
                }
            }
        }
        if checked.is_empty() {
            return Err("a recipe needs at least one field".into());
        }
        let now = now_ms();
        let recipe = Recipe {
            id: format!("recipe-{}", ulid::Ulid::new()),
            site: site.to_string(),
            path: first_segment(url),
            tool: arg_name(tool),
            description: description.to_string(),
            fields: checked,
            created_ms: now,
            verified_ms: now,
            uses: 0,
            repairs: 0,
        };
        let mut state = self.state.lock().await;
        state.retain(|_, existing| {
            !(existing.site == recipe.site
                && existing.path == recipe.path
                && existing.tool == recipe.tool)
        });
        state.insert(recipe.id.clone(), recipe.clone());
        self.save(&state);
        Ok(recipe)
    }

    /// Recipes for this page, verified against the live fields, as extra tools. Repaired
    /// recipes are saved; discarded ones are removed. Returns the tools and each check.
    pub async fn overlay(
        &self,
        site: &str,
        url: &str,
        live: &[RawField],
    ) -> (Vec<PageTool>, Vec<(String, RecipeCheck)>) {
        let path = first_segment(url);
        let mut state = self.state.lock().await;
        let mut tools = Vec::new();
        let mut checks = Vec::new();
        let mut changed = false;
        let ids: Vec<String> = state
            .values()
            .filter(|recipe| {
                site_matches(&recipe.site, site) && (recipe.path.is_empty() || recipe.path == path)
            })
            .map(|recipe| recipe.id.clone())
            .collect();
        for id in ids {
            let Some(recipe) = state.get(&id).cloned() else {
                continue;
            };
            let (check, kept) = verify(&recipe, live);
            checks.push((recipe.tool.clone(), check.clone()));
            match check {
                RecipeCheck::Discarded => {
                    state.remove(&id);
                    changed = true;
                    continue;
                }
                RecipeCheck::Repaired => {
                    if let Some(entry) = state.get_mut(&id) {
                        entry.fields = kept.clone();
                        entry.repairs += 1;
                        entry.verified_ms = now_ms();
                    }
                    changed = true;
                }
                RecipeCheck::Verified => {
                    if let Some(entry) = state.get_mut(&id) {
                        entry.verified_ms = now_ms();
                    }
                }
            }
            let fields = kept
                .iter()
                .filter_map(|field| {
                    let live = live.iter().find(|live| live.locator == field.locator)?;
                    Some(ToolField {
                        arg: field.arg.clone(),
                        label: live.label.clone(),
                        kind: live.kind.clone(),
                        required: live.required,
                        options: live.options.clone(),
                        profile: field.profile.clone().or_else(|| {
                            profile_hint(&live.label, &live.locator, &live.kind).map(str::to_string)
                        }),
                        current: live.value.clone(),
                        hint: hint_for(&live.kind),
                        locator: live.locator.clone(),
                    })
                })
                .collect();
            tools.push(PageTool {
                name: recipe.tool.clone(),
                description: if recipe.description.is_empty() {
                    "Saved recipe for this site".into()
                } else {
                    recipe.description.clone()
                },
                source: "recipe".into(),
                fields,
                submit: String::new(),
            });
        }
        if changed {
            self.save(&state);
        }
        (tools, checks)
    }

    pub async fn used(&self, site: &str, tool: &str) {
        let mut state = self.state.lock().await;
        let mut changed = false;
        for recipe in state.values_mut() {
            if recipe.tool == tool && site_matches(&recipe.site, site) {
                recipe.uses += 1;
                changed = true;
            }
        }
        if changed {
            self.save(&state);
        }
    }
}


/// Device sync (`sync.rs`): the whole document out, and a merged one back in.
impl Recipes {
    pub(super) async fn sync_export(&self) -> serde_json::Value {
        serde_json::to_value(&*self.state.lock().await).unwrap_or_default()
    }

    pub(super) async fn sync_import(&self, value: serde_json::Value) -> anyhow::Result<()> {
        let next: BTreeMap<String, Recipe> = serde_json::from_value(value)?;
        let mut state = self.state.lock().await;
        self.save(&next);
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn greenhouse() -> Extracted {
        serde_json::from_value(json!({
            "url": "https://boards.greenhouse.io/acme/jobs/1",
            "title": "Job Application for Product Manager at Acme",
            "forms": [{
                "name": "Apply for this Job",
                "submit": "Submit Application",
                "fields": [
                    {"label": "First Name *", "kind": "text", "locator": "#first_name", "required": true},
                    {"label": "Last Name *", "kind": "text", "locator": "#last_name", "required": true},
                    {"label": "Email *", "kind": "email", "locator": "#email", "required": true},
                    {"label": "Phone", "kind": "tel", "locator": "#phone"},
                    {"label": "Resume/CV", "kind": "file", "locator": "#resume"},
                    {"label": "LinkedIn Profile", "kind": "text", "locator": "#job_application_answers_attributes_0_text_value"},
                    {"label": "Are you legally authorized to work in Singapore?", "kind": "select", "locator": "#q1", "options": ["Yes", "No"]},
                    {"label": "Password", "kind": "secret", "locator": "#pw"}
                ]
            }]
        }))
        .unwrap_or_default()
    }

    #[test]
    fn forms_become_named_typed_tools_with_profile_hints() {
        let tools = build_tools(&greenhouse(), "boards.greenhouse.io");
        assert_eq!(tools.len(), 1);
        let tool = &tools[0];
        assert_eq!(tool.name, "apply_for_this_job");
        assert_eq!(tool.source, "ats");
        assert_eq!(tool.submit, "Submit Application");
        assert!(
            tool.description
                .starts_with("Greenhouse form: 8 fields, 3 required")
        );
        let hint = |arg: &str| {
            tool.fields
                .iter()
                .find(|field| field.arg == arg)
                .and_then(|field| field.profile.clone())
        };
        assert_eq!(hint("first_name"), Some("firstName".into()));
        assert_eq!(hint("last_name"), Some("lastName".into()));
        assert_eq!(hint("email"), Some("email".into()));
        assert_eq!(hint("phone"), Some("phone".into()));
        assert_eq!(hint("resume_cv"), Some("cvs".into()));
        assert_eq!(hint("linkedin_profile"), Some("linkedin".into()));
        assert_eq!(
            hint("are_you_legally_authorized_to_work"),
            Some("rightToWork".into())
        );
    }

    #[test]
    fn resolve_fills_in_page_order_and_never_secrets() {
        let tools = build_tools(&greenhouse(), "boards.greenhouse.io");
        let args = json!({"email": "a@b.co", "first_name": "Leon", "password": "x", "nope": 1});
        let (fills, problems) = resolve(
            &tools[0],
            args.as_object().unwrap_or(&serde_json::Map::new()),
        );
        assert_eq!(
            fills
                .iter()
                .map(|fill| fill.arg.as_str())
                .collect::<Vec<_>>(),
            ["first_name", "email"]
        );
        assert_eq!(fills[0].locator, "#first_name");
        assert_eq!(problems.len(), 2);
        assert!(
            problems
                .iter()
                .any(|problem| problem.starts_with("password: secret"))
        );
        assert!(
            problems
                .iter()
                .any(|problem| problem.starts_with("nope: no such field"))
        );
        assert!(fill_script(&fills).ends_with(r##"__juno.fill([{"arg":"first_name","kind":"text","locator":"#first_name","value":"Leon"},{"arg":"email","kind":"email","locator":"#email","value":"a@b.co"}])"##));
    }

    #[test]
    fn duplicate_labels_get_distinct_args() {
        let extracted: Extracted = serde_json::from_value(json!({
            "forms": [{"fields": [
                {"label": "Company", "kind": "text", "locator": "#c1"},
                {"label": "Company", "kind": "text", "locator": "#c2"}
            ]}]
        }))
        .unwrap_or_default();
        let tools = build_tools(&extracted, "example.com");
        assert_eq!(tools[0].name, "page_fields");
        assert_eq!(tools[0].fields[1].arg, "company_2");
    }

    #[tokio::test]
    async fn recipes_are_checked_repaired_and_discarded_against_the_live_page() -> anyhow::Result<()>
    {
        let dir = tempfile::tempdir()?;
        let recipes = Recipes::open(JsonStore::at(dir.path().to_path_buf()));
        let live = greenhouse().forms[0].fields.clone();
        let url = "https://boards.greenhouse.io/acme/jobs/1";
        assert!(
            recipes
                .save_recipe(
                    "boards.greenhouse.io",
                    url,
                    "Basics",
                    "",
                    vec![RecipeField {
                        arg: "pw".into(),
                        label: "Password".into(),
                        locator: String::new(),
                        profile: None,
                    }],
                    &live
                )
                .await
                .is_err()
        );
        let saved = recipes
            .save_recipe(
                "boards.greenhouse.io",
                url,
                "Basics",
                "Name and email",
                vec![
                    RecipeField {
                        arg: "given".into(),
                        label: "first name *".into(),
                        locator: String::new(),
                        profile: Some("firstName".into()),
                    },
                    RecipeField {
                        arg: "mail".into(),
                        label: "Email *".into(),
                        locator: String::new(),
                        profile: None,
                    },
                ],
                &live,
            )
            .await
            .map_err(anyhow::Error::msg)?;
        assert_eq!(saved.path, "/acme");
        assert_eq!(saved.fields[0].locator, "#first_name");
        let (tools, checks) = recipes.overlay("boards.greenhouse.io", url, &live).await;
        assert_eq!(checks, vec![("basics".to_string(), RecipeCheck::Verified)]);
        assert_eq!(tools[0].fields.len(), 2);
        assert_eq!(tools[0].fields[1].profile.as_deref(), Some("email"));
        // The site moved the email field: found again by its label.
        let mut moved = live.clone();
        moved[2].locator = "#candidate_email".into();
        let (_, checks) = recipes.overlay("boards.greenhouse.io", url, &moved).await;
        assert_eq!(checks[0].1, RecipeCheck::Repaired);
        assert_eq!(
            recipes.list().await[0].fields[1].locator,
            "#candidate_email"
        );
        // A redesigned page: discarded.
        let (_, checks) = recipes.overlay("boards.greenhouse.io", url, &[]).await;
        assert_eq!(checks[0].1, RecipeCheck::Discarded);
        assert!(recipes.list().await.is_empty());
        Ok(())
    }
}
