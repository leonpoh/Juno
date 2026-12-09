//! The enforced approval gate.
//!
//! Every page-changing call passes through here before it runs: MCP tools via the dispatch guard
//! list, and each primitive inside a `run` script via `ScriptInnerCallHook::gate_primitive`. The
//! gate classifies the call, asks the standing rules, and then:
//!
//! - **allow**: the call proceeds untouched;
//! - **never**: the call is refused, quoting the rule;
//! - **ask**: the call is *held*. An Approve item opens in the Allow inbox and the agent is told
//!   `{status: "awaiting_approval", requestId}`. Re-sending the identical call re-attaches to the
//!   same item and waits again (bounded), so an agent needs no new tool to wait. Once approved,
//!   exactly that call runs, once; if the page's URL changed meanwhile it does not run and the
//!   agent is told to re-plan. Declined calls never run.
//!
//! The agent cannot approve its own action: decisions only arrive through the cockpit's HTTP API.
//!
//! This module is the decision; `api/mcp/guards/handsoff_gate.rs` is the glue that builds a
//! [`GateRequest`] from a live tool call or script primitive.

use super::{
    Handsoff,
    allow::{ItemKind, ItemState, ItemTarget, LabelledValue, OpenItem, Remember},
    audit::{AuditEvent, AuditRecord},
    classify::{ActionInput, ActionKind, classify},
    rules::{Effect, Rule, RuleAction, RuleSource, Scope, Where},
    store::{now_ms, site_of},
};
use sha2::{Digest, Sha256};
use std::time::Duration;

/// How long a payment approval stays open before it lapses.
pub const PAY_APPROVAL_TTL_MS: i64 = 15 * 60 * 1000;

/// What the card offers to remember. Money and anything irreversible-and-outward (submitting,
/// paying) get "just this once" by default; widening is done deliberately in Permissions.
fn remember_options(kind: ActionKind) -> Vec<Remember> {
    match kind {
        ActionKind::Pay | ActionKind::Submit => vec![Remember::Once],
        _ => vec![
            Remember::Once,
            Remember::Errand,
            Remember::Site,
            Remember::Agent,
        ],
    }
}

/// How long one held call waits for the person before returning "awaiting_approval". Below common
/// MCP client timeouts; the agent re-sends the call to keep waiting.
pub const GATE_WAIT: Duration = Duration::from_secs(20);

/// Tools the gate looks at. Reading tools never change a page and are not gated.
pub const GATED_TOOLS: [&str; 5] = ["act", "navigate", "evaluate_in_page", "upload", "tabs"];

/// One call as the gate sees it.
#[derive(Clone, Debug, Default)]
pub struct GateRequest {
    pub session: String,
    pub agent: String,
    pub input: ActionInput,
    pub page: Option<u32>,
    /// The page's URL now; for navigation, where it is going instead.
    pub url: Option<String>,
    pub target_url: Option<String>,
    pub title: Option<String>,
    pub tab_id: Option<i64>,
    /// The target control's node in the page, for pointing at it from the inbox.
    pub target_node: Option<i64>,
    /// Canonical form of the call, hashed into the fingerprint.
    pub call_key: String,
    /// Extra lines for the approval card, such as the file an upload sends.
    pub card_values: Vec<LabelledValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GateOutcome {
    Proceed,
    Refuse(String),
    Hold { item_id: String, message: String },
}

fn fingerprint(request: &GateRequest) -> String {
    let mut hasher = Sha256::new();
    hasher.update(request.session.as_bytes());
    hasher.update([0]);
    hasher.update(request.call_key.as_bytes());
    // The URL is deliberately left out: an approval found for the same call on a page whose URL
    // has since changed must be noticed as stale, not silently treated as a new request.
    format!("approve:{:x}", hasher.finalize())
}

fn ask_phrase(kind: ActionKind) -> &'static str {
    match kind {
        ActionKind::Pay => "Pay or place the order",
        ActionKind::Submit => "Submit",
        ActionKind::CreateAccount => "Create an account",
        ActionKind::ChangeAccount => "Change account settings",
        ActionKind::Delete => "Delete or close",
        ActionKind::ShareFile => "Share a file",
        ActionKind::Script => "Run a script",
        ActionKind::Fill => "Fill in a form",
        ActionKind::Navigate => "Open a page",
        ActionKind::AddToCart => "Add to cart",
        ActionKind::Read => "Read",
    }
}

/// "Click \"Submit application\" on boards.greenhouse.io", for the audit log.
fn describe(request: &GateRequest, kind: ActionKind, site: &str) -> String {
    match &request.input.target {
        Some(target) if !target.name.is_empty() => {
            format!("{} \"{}\" on {site}", ask_phrase(kind), target.name)
        }
        _ => format!("{} on {site} ({})", ask_phrase(kind), request.input.tool),
    }
}

/// Decides one call. Pure with respect to the browser: everything it needs is in `request`.
///
/// When an irreversible step goes ahead on a page, Juno expects its result there, so the
/// `handsoff-proof` effect can keep the page afterwards as proof (see `proof.rs`).
pub async fn evaluate(handsoff: &Handsoff, request: GateRequest, wait: Duration) -> GateOutcome {
    let kind = classify(&request.input);
    let expected = match request.page {
        Some(page) if kind.irreversible() => {
            let site = request
                .target_url
                .as_deref()
                .or(request.url.as_deref())
                .and_then(site_of);
            Some(super::proof::Expected {
                session: request.session.clone(),
                agent: request.agent.clone(),
                page,
                kind,
                action: describe(&request, kind, site.as_deref().unwrap_or("this page")),
                site,
                errand: None,
                approved_by: String::new(),
                at_ms: now_ms(),
            })
        }
        _ => None,
    };
    // The step as Activity shows it; reads are too many and change nothing.
    let step = (kind != ActionKind::Read).then(|| {
        let site = request
            .target_url
            .as_deref()
            .or(request.url.as_deref())
            .and_then(site_of);
        super::steps::Step {
            id: String::new(),
            at_ms: 0,
            session: request.session.clone(),
            agent: request.agent.clone(),
            errand: None,
            action: describe(&request, kind, site.as_deref().unwrap_or("this page")),
            element: request.input.target.as_ref().map(|control| ItemTarget {
                role: control.role.clone(),
                name: control.name.clone(),
                node: request.target_node,
                css: None,
                hint: String::new(),
            }),
            url: request.target_url.clone().or_else(|| request.url.clone()),
            page: request.page,
            tab_id: request.tab_id,
            step: None,
            why: None,
            outcome: super::steps::StepOutcome::Done,
        }
    });
    let outcome = decide(handsoff, request, wait).await;
    if let Some(mut step) = step {
        step.outcome = match &outcome {
            GateOutcome::Proceed => super::steps::StepOutcome::Done,
            GateOutcome::Hold { .. } => super::steps::StepOutcome::Waiting,
            GateOutcome::Refuse(_) => super::steps::StepOutcome::Refused,
        };
        step.errand = handsoff.errand_for_session(&step.session).await;
        if let Some((current, why)) = handsoff.mission.current_step(&step.session).await {
            step.step = Some(current);
            step.why = why;
        }
        handsoff.steps.record(step).await;
    }
    if outcome == GateOutcome::Proceed
        && let Some(mut expected) = expected
    {
        // Every irreversible step that goes ahead was just written to the audit (an approval, a
        // card's window or a rule), so the newest record says who let it through.
        expected.approved_by = match handsoff.audit.recent(1).into_iter().next() {
            Some(record) if record.decided_by == "rule" => record.rule.map_or_else(
                || "A standing rule".to_string(),
                |rule| format!("Your rule \"{rule}\""),
            ),
            // Payment cards are named by their internal id; the person knows them as their OK.
            Some(AuditRecord {
                rule: Some(card), ..
            }) if card.starts_with("Payment card ") => "Your payment approval".into(),
            Some(AuditRecord {
                rule: Some(card), ..
            }) => card,
            _ => "Your approval".into(),
        };
        expected.errand = handsoff.errand_for_session(&expected.session).await;
        handsoff.proofs.expect(expected).await;
    }
    outcome
}

async fn decide(handsoff: &Handsoff, request: GateRequest, wait: Duration) -> GateOutcome {
    let kind = classify(&request.input);
    // Juno's own pages (where approvals are given), extension pages and the browser's internal
    // pages are the person's alone: an agent acting there could approve its own requests or
    // change settings without asking. Checked before anything else, reads included.
    if [request.url.as_deref(), request.target_url.as_deref()]
        .into_iter()
        .flatten()
        .any(super::settings::protected_page)
    {
        return GateOutcome::Refuse(
            "Not allowed: that's one of Juno's pages or the browser's own settings, which only the person uses. To change a setting, ask with juno_settings request; to get the person's OK for something, use juno_ask.".into(),
        );
    }
    if kind == ActionKind::Read {
        return GateOutcome::Proceed;
    }
    // A paused or removed agent (or one whose parent is), or one past today's token allowance,
    // does no more page work.
    handsoff.agents.seen(&request.agent).await;
    if let Some(reason) = handsoff.agents.stopped(&request.agent).await {
        return GateOutcome::Refuse(reason);
    }
    // Paused, stopped and over-budget errands do no more page work.
    if let Some(reason) = handsoff.mission.spend_action(&request.session).await {
        return GateOutcome::Refuse(reason);
    }
    let site = request
        .target_url
        .as_deref()
        .or(request.url.as_deref())
        .and_then(site_of);
    let site_label = site.clone().unwrap_or_else(|| "this page".into());
    let errand = handsoff.errand_for_session(&request.session).await;
    let decision = handsoff
        .rules
        .decide(
            kind,
            Where {
                agent: Some(&request.agent),
                site: site.as_deref(),
                errand: errand.as_deref(),
            },
        )
        .await;
    // After the session read text that tries to instruct it, steps the rules would let through
    // but that could carry out the page's wish are asked about instead.
    let current_site = request.url.as_deref().and_then(site_of);
    handsoff
        .untrusted
        .saw(&request.session, current_site.as_deref())
        .await;
    let taint = match decision.effect {
        Effect::Allow => {
            handsoff
                .untrusted
                .holds(&request.session, kind, site.as_deref())
                .await
        }
        _ => None,
    };
    let effect = if taint.is_some() {
        Effect::Ask
    } else {
        decision.effect
    };
    let action = describe(&request, kind, &site_label);
    let record = |event: AuditEvent, decided_by: &str, rule: Option<&Rule>, item: Option<&str>| {
        let mut record = AuditRecord::new(event, action.clone(), decided_by);
        record.site = site.clone();
        record.agent = Some(request.agent.clone());
        record.session = Some(request.session.clone());
        record.errand = errand.clone();
        record.rule = rule.map(|rule| rule.label.clone());
        record.item = item.map(str::to_string);
        record
    };
    match effect {
        Effect::Allow => {
            if kind.irreversible() {
                handsoff.audit.record(&record(
                    AuditEvent::AllowedByRule,
                    "rule",
                    decision.rule.as_ref(),
                    None,
                ));
            }
            GateOutcome::Proceed
        }
        Effect::Never => {
            handsoff.audit.record(&record(
                AuditEvent::Refused,
                "rule",
                decision.rule.as_ref(),
                None,
            ));
            let label = decision
                .rule
                .as_ref()
                .map_or("a standing rule", |rule| rule.label.as_str());
            GateOutcome::Refuse(format!(
                "Not allowed: the person's rule \"{label}\" says never. Nothing was done. Choose another way that this rule allows, or stop and report this step as Stopped with that reason."
            ))
        }
        Effect::Ask => {
            // The person already approved this sign-up on its card (juno_accounts plan), so the
            // site's own "Create account" button passes without a second ask. The window is
            // bound to the session and site, and closes when the account is marked created.
            if kind == ActionKind::CreateAccount
                && let Some(site) = &site
                && let Some(account) = handsoff
                    .accounts
                    .signup_approved(&request.session, site, now_ms())
                    .await
            {
                let mut approved = record(AuditEvent::Approved, "person", None, None);
                approved.rule = Some(format!("Sign-up card for {account}"));
                handsoff.audit.record(&approved);
                return GateOutcome::Proceed;
            }
            // Likewise the person already approved this application on its review card
            // (juno_jobs draft), so its Submit passes once for that session and site.
            if kind == ActionKind::Submit
                && let Some(site) = &site
                && let Some(job) = handsoff
                    .jobs
                    .submit_approved(&request.session, site, now_ms())
                    .await
            {
                let mut approved = record(AuditEvent::Approved, "person", None, None);
                approved.rule = Some(format!("Review card for {job}"));
                handsoff.audit.record(&approved);
                return GateOutcome::Proceed;
            }
            // And a payment the person approved (juno_pay request) lets the shop's pay button
            // through once for that session and site.
            if kind == ActionKind::Pay
                && let Some(site) = &site
                && let Some(payment) = handsoff
                    .payments
                    .take_press(&request.session, site, now_ms())
                    .await
            {
                let mut approved = record(AuditEvent::Approved, "person", None, None);
                approved.rule = Some(format!("Payment card {payment}"));
                handsoff.audit.record(&approved);
                return GateOutcome::Proceed;
            }
            // An email draft the person approved (juno_mail draft) lets the mail site's Send
            // through once, and only if everything the agent typed on the page was on the card.
            if kind == ActionKind::Submit
                && let Some(site) = &site
            {
                let typed: Vec<String> = match (request.page, request.url.as_deref()) {
                    (Some(page), Some(url)) => handsoff
                        .fills_for(page, url)
                        .await
                        .into_iter()
                        .map(|fill| fill.value)
                        .collect(),
                    _ => Vec::new(),
                };
                if let Some(draft) = handsoff
                    .mail
                    .take_send(&request.session, site, &typed, now_ms())
                    .await
                {
                    let mut sent = record(AuditEvent::MailSent, "person", None, Some(&draft.id));
                    sent.rule = Some(format!("Email card to {}", draft.to));
                    handsoff.audit.record(&sent);
                    return GateOutcome::Proceed;
                }
            }
            let fingerprint = fingerprint(&request);
            if let Some(outcome) = settle(
                handsoff,
                &request,
                &fingerprint,
                kind,
                &site,
                &errand,
                &record,
            )
            .await
            {
                return outcome;
            }
            let mut values = Vec::new();
            if let Some(target) = &request.input.target
                && !target.name.is_empty()
            {
                values.push(LabelledValue {
                    label: "Button".into(),
                    value: target.name.clone(),
                });
            }
            if let (Some(page), Some(url)) = (request.page, request.url.as_deref()) {
                values.extend(handsoff.fills_for(page, url).await);
            }
            values.extend(request.card_values.iter().cloned());
            if let Some(target) = &request.target_url {
                values.push(LabelledValue {
                    label: "Address".into(),
                    value: target.clone(),
                });
            }
            let (headline, detail) = match &taint {
                Some(taint) => {
                    values.insert(
                        0,
                        LabelledValue {
                            label: "The page said".into(),
                            value: format!("\"{}\"", taint.finding.quote),
                        },
                    );
                    (
                        format!("Check this step: {} on {site_label}?", ask_phrase(kind)),
                        Some(format!(
                            "Your agent read text on {} that {}. Pages can't give your agents instructions, so Juno is asking you before anything outside the errand happens.",
                            taint.site.as_deref().unwrap_or("a page"),
                            taint.finding.why
                        )),
                    )
                }
                None => (
                    format!("{} on {site_label}?", ask_phrase(kind)),
                    request.title.clone(),
                ),
            };
            let (item, created) = handsoff
                .inbox
                .open(OpenItem {
                    kind: Some(ItemKind::Approve),
                    fingerprint: fingerprint.clone(),
                    headline,
                    detail,
                    values,
                    cannot_undo: kind
                        .irreversible()
                        .then(|| "This can't be undone once it's done.".to_string()),
                    site: site.clone(),
                    errand: errand.clone(),
                    agent: request.agent.clone(),
                    session: request.session.clone(),
                    page: request.page,
                    browser_tab_id: request.tab_id,
                    url: request.url.clone(),
                    title: request.title.clone(),
                    target: request.input.target.as_ref().map(|control| ItemTarget {
                        role: control.role.clone(),
                        name: control.name.clone(),
                        node: request.target_node,
                        css: None,
                        hint: format!(
                            "The agent will press \"{}\" once you approve in Juno",
                            control.name
                        ),
                    }),
                    // A step held because of page text is approved once, never remembered.
                    remember_options: if taint.is_some() {
                        vec![Remember::Once]
                    } else {
                        remember_options(kind)
                    },
                    // A payment approval is for now, not for tomorrow: prices and baskets change.
                    ttl_ms: (kind == ActionKind::Pay).then_some(PAY_APPROVAL_TTL_MS),
                })
                .await;
            if created {
                handsoff.audit.record(&record(
                    AuditEvent::Held,
                    "rule",
                    decision.rule.as_ref(),
                    Some(&item.id),
                ));
            }
            if !wait.is_zero() {
                handsoff.inbox.wait(&item.id, wait).await;
                if let Some(outcome) = settle(
                    handsoff,
                    &request,
                    &fingerprint,
                    kind,
                    &site,
                    &errand,
                    &record,
                )
                .await
                {
                    return outcome;
                }
            }
            GateOutcome::Hold {
                message: format!(
                    "{{\"status\":\"awaiting_approval\",\"requestId\":\"{}\"}} Held for the person's approval in Juno's Allow inbox: \"{}\". Nothing has been done yet. To keep waiting, send this exact same call again; it runs once approved. Meanwhile you may carry on with other work that does not depend on this page.",
                    item.id, item.headline
                ),
                item_id: item.id,
            }
        }
    }
}

/// Acts on an already-decided item for this call, if there is one.
async fn settle(
    handsoff: &Handsoff,
    request: &GateRequest,
    fingerprint: &str,
    kind: ActionKind,
    site: &Option<String>,
    errand: &Option<String>,
    record: &impl Fn(AuditEvent, &str, Option<&Rule>, Option<&str>) -> AuditRecord,
) -> Option<GateOutcome> {
    let item = handsoff.inbox.find(fingerprint).await?;
    match item.state {
        ItemState::Approved => {
            let item = handsoff.inbox.consume(&item.id).await?;
            if item.url != request.url {
                handsoff
                    .audit
                    .record(&record(AuditEvent::Stale, "browser", None, Some(&item.id)));
                return Some(GateOutcome::Refuse(
                    "The page changed while this step waited for approval, so it was not done. Look at the page again and re-plan; if the step is still needed, send it again and it will be held for approval.".into(),
                ));
            }
            // Only a choice the card offered counts: a payment approved "always" by a crafted
            // request is still a one-off.
            let remembered = item
                .remember
                .filter(|choice| item.remember_options.contains(choice));
            remember(handsoff, &remembered, kind, &request.agent, site, errand).await;
            handsoff.audit.record(&record(
                AuditEvent::Approved,
                "person",
                None,
                Some(&item.id),
            ));
            Some(GateOutcome::Proceed)
        }
        ItemState::Declined => {
            handsoff.inbox.consume(&item.id).await;
            handsoff.audit.record(&record(
                AuditEvent::Declined,
                "person",
                None,
                Some(&item.id),
            ));
            Some(GateOutcome::Refuse(format!(
                "The person declined \"{}\". Nothing was done. Do not retry it; carry on with other work or stop and say so.",
                item.headline
            )))
        }
        _ => None,
    }
}

/// Turns a "remember" choice into a standing rule, so it shows on the ledger and can be revoked.
async fn remember(
    handsoff: &Handsoff,
    remember: &Option<Remember>,
    kind: ActionKind,
    agent: &str,
    site: &Option<String>,
    errand: &Option<String>,
) {
    let scope = match (remember, site, errand) {
        (Some(Remember::Agent), _, _) if !agent.is_empty() => Scope::Agent {
            agent: agent.to_string(),
        },
        (Some(Remember::Site), Some(site), _) => Scope::Site { site: site.clone() },
        (Some(Remember::Errand), _, Some(errand)) => Scope::Errand {
            errand: errand.clone(),
        },
        (Some(Remember::Always), _, _) => Scope::All,
        _ => return,
    };
    let where_ = match &scope {
        Scope::All => "everywhere".to_string(),
        Scope::Agent { agent } => format!("for {agent}"),
        Scope::Site { site } => format!("on {site}"),
        Scope::Errand { errand } => format!("for errand {errand}"),
    };
    let rule = Rule {
        id: format!("remembered-{}", ulid::Ulid::new()),
        scope,
        action: RuleAction::Kind(kind),
        effect: Effect::Allow,
        label: format!("{} {where_}: allowed (remembered)", kind.label()),
        source: RuleSource::Remembered,
        created_ms: now_ms(),
        expires_ms: None,
    };
    if let Err(error) = handsoff.rules.upsert(rule).await {
        tracing::warn!(%error, "could not save a remembered choice");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::handsoff::classify::PageControl;
    use crate::services::handsoff::{
        allow::{DecisionAction, ItemDecision},
        rules::AnyAction,
        store::JsonStore,
    };

    fn handsoff() -> (tempfile::TempDir, Handsoff) {
        let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!());
        let handsoff = Handsoff::with_store(JsonStore::at(dir.path().to_path_buf()));
        (dir, handsoff)
    }

    fn submit_click(url: &str) -> GateRequest {
        GateRequest {
            session: "s1".into(),
            agent: "Claude".into(),
            input: ActionInput {
                tool: "act".into(),
                act_kind: Some("click".into()),
                target: Some(PageControl {
                    role: "button".into(),
                    name: "Submit application".into(),
                }),
                ..ActionInput::default()
            },
            page: Some(3),
            url: Some(url.into()),
            call_key: "act:{\"kind\":\"click\",\"ref\":\"e9\"}".into(),
            ..GateRequest::default()
        }
    }

    async fn decide(
        handsoff: &Handsoff,
        id: &str,
        action: DecisionAction,
        remember: Option<Remember>,
    ) {
        handsoff
            .inbox
            .decide(
                id,
                &ItemDecision {
                    action,
                    remember,
                    answer: None,
                },
            )
            .await;
    }

    #[tokio::test]
    async fn an_irreversible_click_is_held_then_runs_exactly_once_after_approval() {
        let (_dir, handsoff) = handsoff();
        let url = "https://boards.greenhouse.io/acme/jobs/1";
        let GateOutcome::Hold { item_id, message } =
            evaluate(&handsoff, submit_click(url), Duration::ZERO).await
        else {
            panic!("expected a hold");
        };
        assert!(message.contains("awaiting_approval"));
        // Re-sending reattaches to the same item instead of opening a second one.
        let GateOutcome::Hold { item_id: again, .. } =
            evaluate(&handsoff, submit_click(url), Duration::ZERO).await
        else {
            panic!("still held");
        };
        assert_eq!(item_id, again);
        let item = handsoff.inbox.get(&item_id).await;
        assert_eq!(
            item.as_ref().map(|item| item.headline.as_str()),
            Some("Submit on boards.greenhouse.io?")
        );
        decide(&handsoff, &item_id, DecisionAction::Approve, None).await;
        assert_eq!(
            evaluate(&handsoff, submit_click(url), Duration::ZERO).await,
            GateOutcome::Proceed
        );
        // The approval was used up: the next identical submit asks again.
        assert!(matches!(
            evaluate(&handsoff, submit_click(url), Duration::ZERO).await,
            GateOutcome::Hold { .. }
        ));
    }

    #[tokio::test]
    async fn an_approved_signup_card_passes_create_account_once_for_that_session_and_site() {
        use crate::services::handsoff::accounts::{AccountStatus, LoginMethod, PlannedSignup};
        let (_dir, handsoff) = handsoff();
        let create = |session: &str, url: &str| {
            let mut request = submit_click(url);
            request.session = session.into();
            request.input.target = Some(PageControl {
                role: "button".into(),
                name: "Create account".into(),
            });
            request
        };
        let url = "https://acme.wd3.myworkdayjobs.com/en-US/careers/createAccount";
        assert!(matches!(
            evaluate(&handsoff, create("s1", url), Duration::ZERO).await,
            GateOutcome::Hold { .. }
        ));
        let account = handsoff
            .accounts
            .approve(PlannedSignup {
                site: "myworkdayjobs.com".into(),
                login: "leon+myworkdayjobs@gmail.com".into(),
                method: LoginMethod::Email,
                why: "Apply to Acme".into(),
                shared: vec![],
                agent: "Claude".into(),
                session: "s1".into(),
                errand: None,
            })
            .await;
        assert_eq!(
            evaluate(&handsoff, create("s1", url), Duration::ZERO).await,
            GateOutcome::Proceed
        );
        // Another agent does not ride on this approval.
        assert!(matches!(
            evaluate(&handsoff, create("s2", url), Duration::ZERO).await,
            GateOutcome::Hold { .. }
        ));
        handsoff
            .accounts
            .update(&account.id, |account| {
                account.status = AccountStatus::Active
            })
            .await;
        assert!(matches!(
            evaluate(&handsoff, create("s1", url), Duration::ZERO).await,
            GateOutcome::Hold { .. }
        ));
    }

    #[tokio::test]
    async fn an_approved_payment_lets_the_pay_button_through_once() {
        use crate::services::handsoff::payments::{PAY_WINDOW_MS, Payment, PaymentStatus};
        let (_dir, handsoff) = handsoff();
        let pay = |session: &str| {
            let mut request = submit_click("https://checkout.lazada.sg/pay");
            request.session = session.into();
            request.input.target = Some(PageControl {
                role: "button".into(),
                name: "Place order".into(),
            });
            request
        };
        assert!(matches!(
            evaluate(&handsoff, pay("s1"), Duration::ZERO).await,
            GateOutcome::Hold { .. }
        ));
        handsoff
            .payments
            .add(Payment {
                id: "pay-1".into(),
                site: "lazada.sg".into(),
                merchant: "Lazada".into(),
                amount: 4290,
                currency: "SGD".into(),
                items: vec![],
                card_id: "card-1".into(),
                card_label: "Visa ·· 4242".into(),
                agent: "Claude".into(),
                session: "s1".into(),
                errand: None,
                status: PaymentStatus::Approved,
                created_ms: now_ms(),
                approved_until_ms: Some(now_ms() + PAY_WINDOW_MS),
                total_on_page: true,
                receipt: vec![],
                item: None,
                pressed: false,
            })
            .await;
        assert!(matches!(
            evaluate(&handsoff, pay("s2"), Duration::ZERO).await,
            GateOutcome::Hold { .. }
        ));
        assert_eq!(
            evaluate(&handsoff, pay("s1"), Duration::ZERO).await,
            GateOutcome::Proceed
        );
        // Once: a second press asks the person again.
        assert!(matches!(
            evaluate(&handsoff, pay("s1"), Duration::ZERO).await,
            GateOutcome::Hold { .. }
        ));
    }

    #[tokio::test]
    async fn a_declined_action_never_runs() {
        let (_dir, handsoff) = handsoff();
        let url = "https://shop.example/checkout";
        let GateOutcome::Hold { item_id, .. } =
            evaluate(&handsoff, submit_click(url), Duration::ZERO).await
        else {
            panic!("expected a hold");
        };
        decide(&handsoff, &item_id, DecisionAction::Decline, None).await;
        assert!(matches!(
            evaluate(&handsoff, submit_click(url), Duration::ZERO).await,
            GateOutcome::Refuse(message) if message.contains("declined")
        ));
    }

    #[tokio::test]
    async fn a_page_that_changed_while_waiting_is_not_acted_on() {
        let (_dir, handsoff) = handsoff();
        let GateOutcome::Hold { item_id, .. } = evaluate(
            &handsoff,
            submit_click("https://a.example/form"),
            Duration::ZERO,
        )
        .await
        else {
            panic!("expected a hold");
        };
        decide(&handsoff, &item_id, DecisionAction::Approve, None).await;
        // The agent re-sends the same call, but the page has moved on.
        let moved = submit_click("https://a.example/somewhere-else");
        assert!(matches!(
            evaluate(&handsoff, moved, Duration::ZERO).await,
            GateOutcome::Refuse(message) if message.contains("page changed")
        ));
        assert!(
            handsoff
                .audit
                .recent(5)
                .iter()
                .any(|record| record.event == AuditEvent::Stale)
        );
    }

    #[tokio::test]
    async fn waiting_returns_as_soon_as_the_person_decides() {
        let (_dir, handsoff) = handsoff();
        let handsoff = std::sync::Arc::new(handsoff);
        let url = "https://boards.greenhouse.io/acme/jobs/1";
        let pending = {
            let handsoff = handsoff.clone();
            tokio::spawn(async move {
                evaluate(&handsoff, submit_click(url), Duration::from_secs(10)).await
            })
        };
        let item_id = loop {
            tokio::time::sleep(Duration::from_millis(5)).await;
            if let Some(group) = handsoff.inbox.groups().await.first() {
                break group.items[0].id.clone();
            }
        };
        decide(&handsoff, &item_id, DecisionAction::Approve, None).await;
        let outcome = pending.await.unwrap_or_else(|_| unreachable!());
        assert_eq!(outcome, GateOutcome::Proceed);
    }

    #[tokio::test]
    async fn never_rules_refuse_with_the_rule_name_and_remembered_choices_become_rules() {
        let (_dir, handsoff) = handsoff();
        handsoff
            .rules
            .upsert(Rule {
                id: "bank".into(),
                scope: Scope::Site {
                    site: "mybank.com".into(),
                },
                action: RuleAction::Any(AnyAction::Any),
                effect: Effect::Never,
                label: "Banking sites are off-limits".into(),
                source: RuleSource::Person,
                created_ms: 1,
                expires_ms: None,
            })
            .await
            .unwrap_or_else(|_| unreachable!());
        let mut visit = submit_click("https://example.com");
        visit.input = ActionInput {
            tool: "navigate".into(),
            ..ActionInput::default()
        };
        visit.target_url = Some("https://www.mybank.com/login".into());
        assert!(matches!(
            evaluate(&handsoff, visit, Duration::ZERO).await,
            GateOutcome::Refuse(message) if message.contains("Banking sites are off-limits")
        ));

        let url = "https://jobs.lever.co/acme/1";
        // Deleting can be remembered for a site; submitting and paying cannot (one at a time).
        let submit_click = |url: &str| {
            let mut request = submit_click(url);
            request.input.target = Some(PageControl {
                role: "button".into(),
                name: "Delete saved address".into(),
            });
            request
        };
        let GateOutcome::Hold { item_id, .. } =
            evaluate(&handsoff, submit_click(url), Duration::ZERO).await
        else {
            panic!("expected a hold");
        };
        decide(
            &handsoff,
            &item_id,
            DecisionAction::Approve,
            Some(Remember::Site),
        )
        .await;
        assert_eq!(
            evaluate(&handsoff, submit_click(url), Duration::ZERO).await,
            GateOutcome::Proceed
        );
        // Remembered for the site: the next submit there goes ahead without asking.
        let mut next = submit_click(url);
        next.call_key = "act:other".into();
        assert_eq!(
            evaluate(&handsoff, next, Duration::ZERO).await,
            GateOutcome::Proceed
        );
        let audit = handsoff.audit.recent(20);
        assert!(audit.iter().any(|r| r.event == AuditEvent::Refused));
        assert!(
            audit
                .iter()
                .any(|r| r.event == AuditEvent::Approved && r.decided_by == "person")
        );
        assert!(audit.iter().any(|r| r.event == AuditEvent::AllowedByRule));
    }

    #[tokio::test]
    async fn opaque_scripts_and_raw_cdp_are_held_on_a_page_with_a_pay_button() {
        let (_dir, handsoff) = handsoff();
        let controls = vec![PageControl {
            role: "button".into(),
            name: "Pay now".into(),
        }];
        for tool in [
            "evaluate_in_page",
            "cdp:Input.dispatchMouseEvent",
            "cdp:Runtime.evaluate",
        ] {
            let request = GateRequest {
                session: "s1".into(),
                agent: "Claude".into(),
                input: ActionInput {
                    tool: tool.into(),
                    page_controls: controls.clone(),
                    ..ActionInput::default()
                },
                page: Some(1),
                url: Some("https://shop.example/pay".into()),
                call_key: tool.into(),
                ..GateRequest::default()
            };
            assert!(
                matches!(
                    evaluate(&handsoff, request, Duration::ZERO).await,
                    GateOutcome::Hold { .. }
                ),
                "{tool}"
            );
        }
    }
}
