//! `juno_pay`: the agent's side of payments (see `payments.rs` for the whole flow).
//!
//! The agent never handles card data. It asks to pay an amount on a page; the person sees one
//! card with the shop, the amount, what's being bought and which saved card; on approval the
//! browser fills that saved card itself and the gate lets the shop's Pay button through once.

use super::{
    Handsoff,
    allow::{ItemKind, ItemState, LabelledValue, OpenItem, Remember},
    audit::{AuditEvent, AuditRecord},
    checks::site_name,
    payments::{PAY_WINDOW_MS, Payment, PaymentStatus, format_amount, parse_amount, total_on_page},
    store::{now_ms, site_of},
    tools::{error, open_and_wait, schema, str_arg, text},
};
use browseros_core::{BrowserView, PageId, PageJs, payment_cards::PaymentCardSource};
use rmcp::model::{CallToolResult, Tool, ToolAnnotations};
use serde_json::{Value, json};
use std::time::Duration;

pub const PAY_TOOL: &str = "juno_pay";

const DESCRIPTION: &str = "Pay with the person's saved card, only with their OK. Never type or ask for card numbers. action \"request\" with the checkout page id, the total (as shown on the page), currency and what is being bought: Juno checks the person's spending limits and that the total is on the page, then asks the person. Once approved, Juno fills the saved card into the page; you then press the shop's pay button with act (it goes through once). If a security code is still empty, ask the person to type it with juno_ask. After the shop confirms, call \"paid\" with the order number. \"cards\" lists saved cards (network and last four digits only). \"cancel\" drops a payment you won't make.";

#[must_use]
pub fn definition() -> Tool {
    Tool::new(
        PAY_TOOL,
        DESCRIPTION,
        schema(json!({
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": ["request", "paid", "cancel", "cards"]},
                "page": {"type": "integer", "minimum": 1, "description": "The checkout page id."},
                "amount": {"type": "string", "description": "The total to pay, e.g. \"42.90\"."},
                "currency": {"type": "string", "description": "ISO code, e.g. SGD. Default: the person's limits currency."},
                "merchant": {"type": "string", "description": "The shop's name, if not obvious from the site."},
                "items": {"type": "array", "items": {"type": "string"}, "description": "What is being bought, e.g. \"USB-C dock ×1\"."},
                "cardId": {"type": "string", "description": "A saved card from action cards; default is the person's first valid card."},
                "paymentId": {"type": "string"},
                "orderNumber": {"type": "string"},
                "note": {"type": "string"}
            },
            "required": ["action"]
        })),
    )
    .with_annotations(
        ToolAnnotations::with_title("Pay with the person's OK")
            .read_only(false)
            .destructive(true)
            .idempotent(false),
    )
}

fn card_label(network: &str, last_four: &str) -> String {
    let network = match network.to_ascii_lowercase().as_str() {
        "visa" => "Visa".to_string(),
        "mastercard" => "Mastercard".to_string(),
        "amex" | "american express" => "Amex".to_string(),
        other if !other.is_empty() => {
            let mut chars = other.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().collect::<String>() + chars.as_str()
            })
        }
        _ => "Card".to_string(),
    };
    format!("{network} ·· {last_four}")
}

pub async fn call(
    handsoff: &Handsoff,
    session: &str,
    agent: &str,
    args: &Value,
    browser: Option<&BrowserView>,
) -> CallToolResult {
    match str_arg(args, "action").as_deref() {
        Some("cards") => {
            let Some(browser) = browser else {
                return error("juno_pay: the browser is not connected.");
            };
            match browser.list_payment_cards(None).await {
                Ok(inventory) => {
                    let cards: Vec<Value> = inventory
                        .cards
                        .iter()
                        .map(|card| {
                            json!({
                                "cardId": card.card_id,
                                "label": card_label(&card.network, &card.last_four),
                                "expired": card.expired,
                            })
                        })
                        .collect();
                    text(
                        json!({"cards": cards}),
                        if cards.is_empty() {
                            "No saved card. Ask the person to add one in Juno's Wallet (juno_ask kind \"permission\")."
                        } else {
                            "Saved cards, metadata only."
                        },
                    )
                }
                Err(failure) => error(format!("juno_pay cards: {}", failure.message)),
            }
        }
        Some("request") => request(handsoff, session, agent, args, browser).await,
        Some("paid" | "cancel") => {
            let paid = str_arg(args, "action").as_deref() == Some("paid");
            let Some(id) = str_arg(args, "paymentId") else {
                return error("juno_pay: \"paymentId\" is required.");
            };
            let Some(payment) = handsoff.payments.get(&id).await else {
                return error(format!("juno_pay: no payment {id}."));
            };
            if payment.session != session {
                return error("juno_pay: that payment belongs to another agent.");
            }
            if paid && payment.status != PaymentStatus::Approved {
                return error(
                    "juno_pay paid: this payment was not approved, so it can't have been made through Juno.",
                );
            }
            let order = str_arg(args, "orderNumber");
            let note = str_arg(args, "note");
            let payment = handsoff
                .payments
                .update(&id, |payment| {
                    payment.status = if paid {
                        PaymentStatus::Paid
                    } else {
                        PaymentStatus::NotCompleted
                    };
                    if let Some(order) = &order {
                        payment.receipt.push(LabelledValue {
                            label: "Order".into(),
                            value: order.clone(),
                        });
                    }
                    if let Some(note) = &note {
                        payment.receipt.push(LabelledValue {
                            label: "Note".into(),
                            value: note.clone(),
                        });
                    }
                })
                .await;
            if let Some(payment) = &payment {
                let mut record = AuditRecord::new(
                    AuditEvent::PaymentChanged,
                    format!(
                        "{} {} to {}",
                        if paid { "Paid" } else { "Did not pay" },
                        format_amount(payment.amount, &payment.currency),
                        payment.merchant
                    ),
                    "agent",
                );
                record.site = Some(payment.site.clone());
                record.session = Some(session.to_string());
                record.agent = Some(agent.to_string());
                handsoff.audit.record(&record);
            }
            text(
                json!({"paymentId": id, "status": if paid { "paid" } else { "not_completed" }}),
                "Recorded.",
            )
        }
        _ => error("juno_pay: action must be request, paid, cancel or cards."),
    }
}

async fn request(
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
        return error("juno_pay request: \"page\" (the checkout page) is required.");
    };
    let Some(amount) = str_arg(args, "amount").as_deref().and_then(parse_amount) else {
        return error("juno_pay request: \"amount\" must be the total, like \"42.90\".");
    };
    let Some(browser) = browser else {
        return error("juno_pay: the browser is not connected.");
    };
    let limits = handsoff.payments.ledger().await.limits;
    let currency = str_arg(args, "currency")
        .map(|currency| currency.to_ascii_uppercase())
        .unwrap_or_else(|| limits.currency.clone());
    let session_page = match browser.page_session(PageId(page)).await {
        Ok(session_page) => session_page,
        Err(failure) => {
            return error(format!(
                "juno_pay: page {page} is not available ({failure})"
            ));
        }
    };
    let url = session_page.url.clone();
    let Some(site) = site_of(&url) else {
        return error("juno_pay: the checkout page has no site.");
    };
    // The total must be visible on the checkout page, so the person approves what the shop
    // will actually charge, not a number the agent made up.
    let page_text: String = PageJs::isolated(&session_page.session)
        .timeout(Duration::from_secs(5))
        .eval("document.body ? document.body.innerText.slice(0, 200000) : ''")
        .await
        .unwrap_or_default();
    let on_page = total_on_page(&page_text, amount);
    if !on_page {
        return error(format!(
            "juno_pay request: {} isn't shown on this page. Use the exact total from the checkout page, including delivery and tax.",
            format_amount(amount, &currency)
        ));
    }
    let errand = handsoff.errand_for_session(session).await;
    if let Err(refusal) = handsoff
        .payments
        .check_limits(amount, &currency, errand.as_deref(), now_ms())
        .await
    {
        return text(
            json!({"status": "over_limit"}),
            refusal.message(&limits.currency),
        );
    }
    let cards = match browser.list_payment_cards(Some(PageId(page))).await {
        Ok(inventory) => inventory.cards,
        Err(failure) => {
            return error(format!(
                "juno_pay: cards are unavailable ({})",
                failure.message
            ));
        }
    };
    let card = match str_arg(args, "cardId") {
        Some(id) => cards.iter().find(|card| card.card_id == id),
        None => cards.iter().find(|card| !card.expired),
    };
    let Some(card) = card else {
        let item = open_and_wait(
            handsoff,
            OpenItem {
                kind: Some(ItemKind::Permission),
                fingerprint: "wallet:add-card".into(),
                headline: "Add a card so your agent can pay".into(),
                detail: Some(format!(
                    "Waiting to pay {} on {site}. Add a card in Wallet; it is saved in the browser, encrypted, and the agent never sees the number.",
                    format_amount(amount, &currency)
                )),
                site: Some(site.clone()),
                errand,
                agent: agent.to_string(),
                session: session.to_string(),
                ..OpenItem::default()
            },
        )
        .await;
        return text(
            json!({"status": "no_card", "requestId": item.id}),
            "No saved card. The person was asked to add one; call request again later.",
        );
    };
    let merchant = str_arg(args, "merchant").unwrap_or_else(|| site_name(&site));
    let items: Vec<String> = args
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let label = card_label(&card.network, &card.last_four);
    let mut values = vec![
        LabelledValue {
            label: "Amount".into(),
            value: format_amount(amount, &currency),
        },
        LabelledValue {
            label: "Shop".into(),
            value: format!("{merchant} ({site})"),
        },
        LabelledValue {
            label: "Card".into(),
            value: label.clone(),
        },
    ];
    if !items.is_empty() {
        values.push(LabelledValue {
            label: "For".into(),
            value: items.join(", "),
        });
    }
    if !currency.eq_ignore_ascii_case(&limits.currency) {
        values.push(LabelledValue {
            label: "Note".into(),
            value: format!(
                "Charged in {currency}; your limits are in {}",
                limits.currency
            ),
        });
    }
    let fingerprint = format!("pay:{session}:{site}:{amount}:{currency}");
    let item = open_and_wait(
        handsoff,
        OpenItem {
            kind: Some(ItemKind::Approve),
            fingerprint: fingerprint.clone(),
            headline: format!("Pay {} to {merchant}?", format_amount(amount, &currency)),
            detail: Some(
                "The browser fills your saved card; the agent never sees the number.".into(),
            ),
            values,
            cannot_undo: Some(
                "Charges your card. Getting money back depends on the shop's refund policy.".into(),
            ),
            site: Some(site.clone()),
            errand: errand.clone(),
            agent: agent.to_string(),
            session: session.to_string(),
            page: Some(page),
            url: Some(url.clone()),
            remember_options: vec![Remember::Once],
            ..OpenItem::default()
        },
    )
    .await;
    match item.state {
        ItemState::Pending | ItemState::Later => {
            return text(
                json!({"status": "awaiting_approval", "requestId": item.id}),
                "The payment card is with the person. Call request again with the same total to keep waiting; don't press pay.",
            );
        }
        ItemState::Declined => {
            return text(
                json!({"status": "declined"}),
                "The person declined this payment. Don't pay; report it in your status.",
            );
        }
        ItemState::Approved | ItemState::Done => {}
    }
    let now = now_ms();
    let payment = handsoff
        .payments
        .add(Payment {
            id: format!("pay-{}", ulid::Ulid::new()),
            site: site.clone(),
            merchant,
            amount,
            currency: currency.clone(),
            items,
            card_id: card.card_id.clone(),
            card_label: label.clone(),
            agent: agent.to_string(),
            session: session.to_string(),
            errand,
            status: PaymentStatus::Approved,
            created_ms: now,
            approved_until_ms: Some(now + PAY_WINDOW_MS),
            total_on_page: on_page,
            receipt: Vec::new(),
            item: Some(item.id.clone()),
            pressed: false,
        })
        .await;
    let mut record = AuditRecord::new(
        AuditEvent::Approved,
        format!(
            "Pay {} to {}",
            format_amount(amount, &currency),
            payment.merchant
        ),
        "person",
    );
    record.site = Some(site);
    record.session = Some(session.to_string());
    record.agent = Some(agent.to_string());
    record.item = Some(item.id);
    handsoff.audit.record(&record);
    // The browser fills the saved card; only field kinds come back.
    let filled = browser
        .fill_payment_card(
            PageId(page),
            PaymentCardSource::Saved {
                card_id: card.card_id.clone(),
            },
        )
        .await;
    match filled {
        Ok(outcome) => text(
            json!({
                "status": "approved",
                "paymentId": payment.id,
                "card": label,
                "filledFields": outcome.filled_fields,
                "missingFields": outcome.missing_fields,
            }),
            if outcome.missing_fields.is_empty() {
                "Approved and card filled. Press the shop's pay button with act now (it goes through once), then call paid with the order number."
            } else {
                "Approved and card filled, but some fields are empty (often the security code). Ask the person to type them in the page with juno_ask kind \"other\", then press pay."
            },
        ),
        Err(failure) => text(
            json!({"status": "approved_not_filled", "paymentId": payment.id, "code": failure.code}),
            format!(
                "Approved, but the browser couldn't fill the card ({}). Ask the person to finish paying in the page with juno_ask.",
                failure.message
            ),
        ),
    }
}
