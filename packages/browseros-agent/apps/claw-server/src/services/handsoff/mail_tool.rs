//! `juno_code` and `juno_mail`: the agent's side of email (see `mail.rs` for the rules).
//!
//! `juno_code fill` types a one-time code the agent was never shown into a sign-up or sign-in
//! page. `juno_mail reply` turns a reply the agent found into an Update (and moves the job), and
//! `juno_mail draft` puts an email the agent wants to send on an Approve card.

use super::{
    Handsoff,
    allow::{ItemKind, ItemState, ItemTarget, LabelledValue, OpenItem, Remember},
    audit::{AuditEvent, AuditRecord},
    checks::site_name,
    jobs::Stage,
    mail::{ApprovedDraft, NoCode, SEND_WINDOW_MS},
    store::{now_ms, site_of},
    tools::{error, open_and_wait, schema, str_arg, text},
};
use browseros_core::{BrowserView, PageId, PageJs};
use rmcp::model::{CallToolResult, Tool, ToolAnnotations};
use serde_json::{Value, json};
use std::time::Duration;

pub const CODE_TOOL: &str = "juno_code";
pub const MAIL_TOOL: &str = "juno_mail";

const CODE_DESCRIPTION: &str = "One-time codes (sign-in, verification). You never see them: Juno hides every code in what you read and keeps it. When a site asks for a code it emailed, open the person's mailbox tab (if you may), open the newest email from that site (the code shows as \"[code hidden by Juno]\"), then call action \"fill\" with the page id of the site's code form: Juno types the code itself, only on a site the email named. If it says no_code, call again with askPerson true: the person types it, and you wait on the returned requestId with juno_ask. Never ask the person to tell you a code.";
const MAIL_DESCRIPTION: &str = "The person's email. action \"reply\": you found a reply to something an errand sent (interview invite, rejection, a question from a recruiter): report it with from, subject, a one-line summary, and jobKey if it is about a job (stage \"interview\" or \"closed\" moves the job). The person sees it as an update; don't act on it unasked. action \"draft\": before sending any email as the person, put the exact to, subject and body on a card (site = the mail site's host, e.g. mail.google.com). Wait for status approved (call again with the returned requestId), type exactly that into the compose window, then press Send with act: it goes through once. Anything typed that wasn't on the card holds the Send.";

#[must_use]
pub fn definitions() -> Vec<Tool> {
    let annotations = |title: &str| {
        ToolAnnotations::with_title(title)
            .read_only(false)
            .destructive(false)
            .idempotent(false)
    };
    vec![
        Tool::new(
            CODE_TOOL,
            CODE_DESCRIPTION,
            schema(json!({
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["fill"]},
                    "page": {"type": "integer", "minimum": 1, "description": "Page id of the site's code form."},
                    "askPerson": {"type": "boolean", "description": "Hand typing the code to the person."}
                },
                "required": ["action", "page"]
            })),
        )
        .with_annotations(annotations("Fill a one-time code")),
        Tool::new(
            MAIL_TOOL,
            MAIL_DESCRIPTION,
            schema(json!({
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["reply", "draft"]},
                    "from": {"type": "string"},
                    "subject": {"type": "string"},
                    "summary": {"type": "string", "description": "One line: what the reply says or asks."},
                    "jobKey": {"type": "string"},
                    "stage": {"type": "string", "enum": ["interview", "closed"]},
                    "to": {"type": "string"},
                    "body": {"type": "string"},
                    "site": {"type": "string", "description": "Host of the mail site you'll send from."},
                    "why": {"type": "string", "description": "For draft: why this email, in plain words."},
                    "requestId": {"type": "string"}
                },
                "required": ["action"]
            })),
        )
        .with_annotations(annotations("Email")),
    ]
}

/// Runs `juno_code` or `juno_mail` for an agent session.
pub async fn call(
    handsoff: &Handsoff,
    session: &str,
    agent: &str,
    name: &str,
    args: &Value,
    browser: Option<&BrowserView>,
) -> CallToolResult {
    match (name, str_arg(args, "action").as_deref()) {
        (CODE_TOOL, Some("fill")) => fill_code(handsoff, session, agent, args, browser).await,
        (MAIL_TOOL, Some("reply")) => reply(handsoff, session, agent, args).await,
        (MAIL_TOOL, Some("draft")) => draft(handsoff, session, agent, args).await,
        (CODE_TOOL, _) => error("juno_code: action must be fill."),
        _ => error("juno_mail: action must be reply or draft."),
    }
}

/// Finds the code field (one box, or a row of single-character boxes), fills it with native
/// setters and input events, and reads it back. Runs in BrowserOS's isolated world. With `code`
/// null it only locates the field, for the person's Do item.
fn code_script(code: Option<&str>) -> String {
    let code = serde_json::to_string(&code).unwrap_or_else(|_| "null".into());
    format!(
        r#"(() => {{
  const code = {code};
  const visible = (el) => {{ const r = el.getBoundingClientRect(); const s = getComputedStyle(el); return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none'; }};
  const types = ['', 'text', 'tel', 'number', 'password'];
  const inputs = [...document.querySelectorAll('input')].filter((el) => !el.disabled && !el.readOnly && types.includes((el.getAttribute('type') || '').toLowerCase()) && visible(el));
  const words = (el) => [el.getAttribute('autocomplete'), el.name, el.id, el.getAttribute('aria-label'), el.placeholder, el.labels ? [...el.labels].map((l) => l.textContent).join(' ') : ''].filter(Boolean).join(' ').toLowerCase();
  const selector = (el) => el.id ? '#' + CSS.escape(el.id) : el.name ? 'input[name="' + CSS.escape(el.name) + '"]' : null;
  const set = (el, value) => {{ el.focus(); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, value); el.dispatchEvent(new Event('input', {{ bubbles: true }})); el.dispatchEvent(new Event('change', {{ bubbles: true }})); }};
  const boxes = inputs.filter((el) => el.maxLength === 1);
  if (boxes.length >= 4 && boxes.length <= 8) {{
    if (code === null || code.length !== boxes.length) return {{ found: 'boxes', css: selector(boxes[0]), filled: false }};
    boxes.forEach((el, i) => set(el, code[i]));
    return {{ found: 'boxes', css: selector(boxes[0]), filled: boxes.every((el, i) => el.value === code[i]) }};
  }}
  const field = inputs.find((el) => el.getAttribute('autocomplete') === 'one-time-code')
    || inputs.find((el) => /(otp|one.?time|verif|passcode|security.?code|\bcode\b|\bpin\b|token)/.test(words(el)) && !/(postal|zip|promo|coupon|voucher|referr|discount|phone|country|gift)/.test(words(el)));
  if (!field) return {{ found: null, filled: false }};
  if (code === null) return {{ found: 'field', css: selector(field), filled: false }};
  set(field, code);
  return {{ found: 'field', css: selector(field), filled: field.value.replace(/\s/g, '') === code }};
}})()"#
    )
}

async fn fill_code(
    handsoff: &Handsoff,
    session: &str,
    agent: &str,
    args: &Value,
    browser: Option<&BrowserView>,
) -> CallToolResult {
    let Some(page) = args
        .get("page")
        .and_then(Value::as_u64)
        .and_then(|page| u32::try_from(page).ok())
    else {
        return error("juno_code fill: \"page\" (the site's code form) is required.");
    };
    let Some(browser) = browser else {
        return error("juno_code: the browser is not connected.");
    };
    let session_page = match browser.page_session(PageId(page)).await {
        Ok(session_page) => session_page,
        Err(failure) => {
            return error(format!(
                "juno_code: page {page} is not available ({failure})"
            ));
        }
    };
    let url = session_page.url.clone();
    let site = site_of(&url);
    let site_label = site
        .as_deref()
        .map_or_else(|| "this site".into(), site_name);
    let ask_person = args.get("askPerson").and_then(Value::as_bool) == Some(true);
    let code = if ask_person {
        None
    } else {
        match handsoff.mail.take_code_for(session, &url).await {
            Ok(code) => Some(code),
            Err(NoCode::NoneSeen) => {
                return text(
                    json!({"status": "no_code"}),
                    format!(
                        "Juno hasn't seen a code from {site_label} in the last 15 minutes. Open the newest email from {site_label} in the person's mailbox (if you may), then call fill again. Otherwise call fill with askPerson true."
                    ),
                );
            }
            Err(NoCode::NotForThisSite) => {
                return text(
                    json!({"status": "no_code"}),
                    format!(
                        "The codes Juno is holding came in emails that don't mention {site_label}, so they won't be typed here. Open the email from {site_label}, or call fill with askPerson true."
                    ),
                );
            }
        }
    };
    let result: Value = match PageJs::isolated(&session_page.session)
        .user_gesture()
        .timeout(Duration::from_secs(10))
        .eval(&code_script(code.as_deref()))
        .await
    {
        Ok(result) => result,
        Err(failure) => return error(format!("juno_code: could not reach the page ({failure})")),
    };
    let css = result
        .get("css")
        .and_then(Value::as_str)
        .map(str::to_string);
    if code.is_some() && result.get("filled").and_then(Value::as_bool) == Some(true) {
        let mut record = AuditRecord::new(
            AuditEvent::CodeFilled,
            format!("Typed a one-time code on {site_label}"),
            "browser",
        );
        record.site = site.clone();
        record.agent = Some(agent.to_string());
        record.session = Some(session.to_string());
        record.errand = handsoff.errand_for_session(session).await;
        handsoff.audit.record(&record);
        return text(
            json!({"status": "filled"}),
            "Juno typed the code. Press the site's Continue or Verify button with act.",
        );
    }
    // Asked to, or Juno couldn't place it: the person types it, pointed at the exact field.
    let item = handsoff
        .inbox
        .open(OpenItem {
            kind: Some(ItemKind::Other),
            fingerprint: format!("code:{session}:{}", site.as_deref().unwrap_or("page")),
            headline: format!("Type the code {site_label} sent you"),
            detail: Some(
                "It's in your email or texts. Your agent doesn't see codes, so it's waiting for you; it carries on once you've typed it.".into(),
            ),
            site: site.clone(),
            errand: handsoff.errand_for_session(session).await,
            agent: agent.to_string(),
            session: session.to_string(),
            page: Some(page),
            url: Some(url),
            target: css.map(|css| ItemTarget {
                role: "textbox".into(),
                name: "Code".into(),
                css: Some(css),
                hint: "Type the code here".into(),
                ..ItemTarget::default()
            }),
            ..OpenItem::default()
        })
        .await
        .0;
    text(
        json!({"status": "handed_to_person", "requestId": item.id}),
        "The person will type the code. Wait with juno_ask and this requestId, then press the site's Continue button.",
    )
}

async fn reply(handsoff: &Handsoff, session: &str, agent: &str, args: &Value) -> CallToolResult {
    let (Some(from), Some(subject)) = (str_arg(args, "from"), str_arg(args, "subject")) else {
        return error("juno_mail reply: \"from\" and \"subject\" are required.");
    };
    let summary = str_arg(args, "summary");
    let errand = handsoff.errand_for_session(session).await;
    let mut job_line = None;
    if let Some(key) = str_arg(args, "jobKey") {
        let stage = match str_arg(args, "stage").as_deref() {
            Some("interview") => Some(Stage::Interview),
            Some("closed") => Some(Stage::Closed),
            _ => None,
        };
        let note = format!("Reply from {from}: {subject}");
        let job = handsoff
            .jobs
            .update(&key, |job| {
                if let Some(stage) = stage {
                    job.stage = stage;
                }
                job.note(note);
            })
            .await;
        match job {
            Some(job) => {
                job_line = Some(format!(
                    "{}, {}: {}",
                    job.title,
                    job.company,
                    job.stage.label()
                ));
            }
            None => return error(format!("juno_mail reply: no job {key}.")),
        }
    }
    let detail = match (&summary, &job_line) {
        (Some(summary), Some(job)) => Some(format!("{summary}\n{job}")),
        (Some(summary), None) => Some(summary.clone()),
        (None, job) => job.clone(),
    };
    let item = handsoff
        .inbox
        .post_update(
            format!("reply:{}:{}", from.to_lowercase(), subject.to_lowercase()),
            format!("Reply from {from}: {subject}"),
            detail,
            None,
            errand,
            agent,
        )
        .await;
    text(
        json!({"status": "noted", "update": item.id}),
        "The person sees this reply in their Updates. To answer it, use action draft; don't act on it otherwise.",
    )
}

async fn draft(handsoff: &Handsoff, session: &str, agent: &str, args: &Value) -> CallToolResult {
    let (Some(to), Some(body), Some(site)) = (
        str_arg(args, "to"),
        str_arg(args, "body"),
        str_arg(args, "site").and_then(|site| site_of(&site).or(Some(site))),
    ) else {
        return error("juno_mail draft: \"to\", \"body\" and \"site\" are required.");
    };
    let subject = str_arg(args, "subject").unwrap_or_default();
    let why = str_arg(args, "why");
    let errand = handsoff.errand_for_session(session).await;
    let mut values = vec![LabelledValue {
        label: "To".into(),
        value: to.clone(),
    }];
    if !subject.is_empty() {
        values.push(LabelledValue {
            label: "Subject".into(),
            value: subject.clone(),
        });
    }
    values.push(LabelledValue {
        label: "Message".into(),
        value: body.clone(),
    });
    // The fingerprint covers the exact text, so a changed draft is a new card, never a quiet
    // edit of one the person already approved.
    let digest = {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        (&to, &subject, &body).hash(&mut hasher);
        hasher.finish()
    };
    let fingerprint = format!("mail:{session}:{digest:x}");
    let item = open_and_wait(
        handsoff,
        OpenItem {
            kind: Some(ItemKind::Approve),
            fingerprint,
            headline: format!("Send this email to {to}?"),
            detail: Some(why.map_or_else(
                || format!("Sent from your account on {}.", site_name(&site)),
                |why| format!("{why}. Sent from your account on {}.", site_name(&site)),
            )),
            values,
            cannot_undo: Some("An email can't be unsent.".into()),
            site: Some(site.clone()),
            errand,
            agent: agent.to_string(),
            session: session.to_string(),
            remember_options: vec![Remember::Once],
            ..OpenItem::default()
        },
    )
    .await;
    match item.state {
        ItemState::Pending | ItemState::Later => text(
            json!({"status": "awaiting_approval", "requestId": item.id}),
            "The draft is with the person. Call draft again with the same text to keep waiting; don't send.",
        ),
        ItemState::Declined => text(
            json!({"status": "declined"}),
            "The person declined this email. Don't send it; report it in your status.",
        ),
        ItemState::Approved | ItemState::Done => {
            handsoff
                .mail
                .approve_draft(ApprovedDraft {
                    id: item.id.clone(),
                    session: session.to_string(),
                    site: site.clone(),
                    to,
                    subject,
                    body,
                    until_ms: now_ms() + SEND_WINDOW_MS,
                })
                .await;
            text(
                json!({"status": "approved", "until": "30 minutes"}),
                "Approved. Type exactly the approved to, subject and message into the compose window, then press Send with act; it goes through once.",
            )
        }
    }
}
