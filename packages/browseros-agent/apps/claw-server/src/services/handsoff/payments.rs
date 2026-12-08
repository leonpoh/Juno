//! Agent payments: the person's saved cards, used by an agent only with the person's OK.
//!
//! ```text
//!  person: adds a card in the browser's own card settings (encrypted by the browser; Juno and
//!          the agent only ever see network, last four digits and expiry)
//!  agent:  juno_pay request {page, amount, items}
//!            ─► limits (per payment, per day, per errand) ─► total checked on the live page
//!            ─► payment card in the Allow inbox: "Pay S$42.90 to lazada.sg?"
//!            ─► approved: the browser fills the saved card into the page (payment_cards fill),
//!               and the gate lets that session press the shop's Pay button once, within 15 min
//!  agent:  juno_pay paid {receipt} ─► spend recorded, window closed
//! ```
//!
//! The upstream `payment_cards` tool stays, but under Juno an agent can't add a card, can't fill
//! a card it typed itself, and can fill a saved card only inside an approved payment's window
//! (enforced in the gate, see `wallet_guard`). Payment history is sealed with the profile's key.

// Amounts are minor units written as dollars_cents (`42_90` is S$42.90), so the grouping is
// deliberate.
#![allow(clippy::inconsistent_digit_grouping)]

use super::{
    allow::LabelledValue,
    profile::{load_or_create_key, open, seal},
    store::{JsonStore, now_ms, site_matches},
};
use ring::aead::LessSafeKey;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;

const PAYMENTS_FILE: &str = "payments.enc";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// How long an approved payment may take to go through at the shop.
pub const PAY_WINDOW_MS: i64 = 15 * 60 * 1000;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    /// The currency limits are counted in; payments in another currency always ask and never
    /// count as within limits, since Juno doesn't convert.
    pub currency: String,
    /// In minor units (cents).
    pub per_payment: i64,
    pub per_day: i64,
    pub per_errand: i64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            currency: "SGD".into(),
            per_payment: 100_00,
            per_day: 200_00,
            per_errand: 300_00,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentStatus {
    /// The payment card is with the person.
    Requested,
    Approved,
    Declined,
    Paid,
    /// Approved, but the window passed without a receipt.
    Expired,
    /// The shop refused or the agent stopped.
    NotCompleted,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Payment {
    pub id: String,
    pub site: String,
    pub merchant: String,
    pub amount: i64,
    pub currency: String,
    #[serde(default)]
    pub items: Vec<String>,
    /// Browser card id and its label ("Visa ·· 4242"); never the number.
    pub card_id: String,
    pub card_label: String,
    pub agent: String,
    pub session: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errand: Option<String>,
    pub status: PaymentStatus,
    pub created_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_until_ms: Option<i64>,
    /// Whether the total was found on the page when asked.
    #[serde(default)]
    pub total_on_page: bool,
    #[serde(default)]
    pub receipt: Vec<LabelledValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// The shop's pay button was let through once for this approval.
    #[serde(default)]
    pub pressed: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ledger {
    #[serde(default)]
    pub payments: Vec<Payment>,
    #[serde(default)]
    pub limits: Limits,
}

/// Parses "42.90", "S$1,042.9" or "1042" into minor units. Two decimals; anything else is refused.
#[must_use]
pub fn parse_amount(text: &str) -> Option<i64> {
    let cleaned: String = text
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let (whole, cents) = match cleaned.split_once('.') {
        Some((whole, cents)) if cents.len() <= 2 && !cents.contains('.') => {
            (whole, format!("{cents:0<2}"))
        }
        Some(_) => return None,
        None => (cleaned.as_str(), "00".to_string()),
    };
    let whole: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let cents: i64 = cents.parse().ok()?;
    let total = whole.checked_mul(100)?.checked_add(cents)?;
    (total > 0).then_some(total)
}

/// "S$42.90" for SGD, "USD 42.90" otherwise.
#[must_use]
pub fn format_amount(amount: i64, currency: &str) -> String {
    let body = format!("{}.{:02}", amount / 100, amount % 100);
    match currency.to_ascii_uppercase().as_str() {
        "SGD" => format!("S${body}"),
        "USD" => format!("US${body}"),
        "EUR" => format!("€{body}"),
        "GBP" => format!("£{body}"),
        other => format!("{other} {body}"),
    }
}

/// Whether a total shows up in the page's text, in any common format (42.90, 42.9 not, 1,042.90).
#[must_use]
pub fn total_on_page(page_text: &str, amount: i64) -> bool {
    let plain = format!("{}.{:02}", amount / 100, amount % 100);
    let whole = amount / 100;
    let grouped = {
        let digits = whole.to_string();
        let mut out = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(c);
        }
        format!("{out}.{:02}", amount % 100)
    };
    page_text.contains(&plain) || page_text.contains(&grouped)
}

/// Why a payment can't be asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LimitRefusal {
    PerPayment(i64),
    PerDay { limit: i64, spent: i64 },
    PerErrand { limit: i64, spent: i64 },
}

impl LimitRefusal {
    #[must_use]
    pub fn message(&self, currency: &str) -> String {
        match self {
            Self::PerPayment(limit) => format!(
                "Over the person's limit of {} for one payment. Don't pay; tell the person in your status and let them raise the limit or pay themselves.",
                format_amount(*limit, currency)
            ),
            Self::PerDay { limit, spent } => format!(
                "Today's spending limit of {} would be passed ({} spent). Don't pay; report it.",
                format_amount(*limit, currency),
                format_amount(*spent, currency)
            ),
            Self::PerErrand { limit, spent } => format!(
                "This errand's limit of {} would be passed ({} spent). Don't pay; report it.",
                format_amount(*limit, currency),
                format_amount(*spent, currency)
            ),
        }
    }
}

pub struct Payments {
    store: JsonStore,
    key: Option<LessSafeKey>,
    state: Mutex<Ledger>,
}

impl Payments {
    #[must_use]
    pub fn open(store: JsonStore) -> Self {
        let key = load_or_create_key(&store).ok();
        let ledger = key
            .as_ref()
            .and_then(|key| {
                let sealed = store.load_bytes(PAYMENTS_FILE).ok()??;
                open(key, &sealed)
                    .ok()
                    .and_then(|plain| serde_json::from_slice(&plain).ok())
            })
            .unwrap_or_default();
        Self {
            store,
            key,
            state: Mutex::new(ledger),
        }
    }

    fn save(&self, ledger: &Ledger) {
        let Some(key) = &self.key else {
            tracing::warn!("payments key unavailable; ledger not saved");
            return;
        };
        let result = serde_json::to_vec(ledger)
            .map_err(anyhow::Error::from)
            .and_then(|plain| seal(key, &plain))
            .and_then(|sealed| self.store.save_bytes(PAYMENTS_FILE, &sealed));
        if let Err(error) = result {
            tracing::warn!(%error, "could not save payments");
        }
    }

    /// The ledger with approvals past their window marked expired.
    pub async fn ledger(&self) -> Ledger {
        let mut state = self.state.lock().await;
        let now = now_ms();
        let mut changed = false;
        for payment in &mut state.payments {
            if payment.status == PaymentStatus::Approved
                && payment.approved_until_ms.is_some_and(|until| until <= now)
            {
                payment.status = PaymentStatus::Expired;
                payment.approved_until_ms = None;
                changed = true;
            }
        }
        if changed {
            self.save(&state);
        }
        state.clone()
    }

    pub async fn set_limits(&self, limits: Limits) {
        let mut state = self.state.lock().await;
        state.limits = limits;
        self.save(&state);
    }

    /// Spend that counts against limits: paid, plus approved and not yet expired.
    fn committed(payment: &Payment, now: i64) -> bool {
        payment.status == PaymentStatus::Paid
            || (payment.status == PaymentStatus::Approved
                && payment.approved_until_ms.is_some_and(|until| until > now))
    }

    pub async fn check_limits(
        &self,
        amount: i64,
        currency: &str,
        errand: Option<&str>,
        now: i64,
    ) -> Result<(), LimitRefusal> {
        let state = self.state.lock().await;
        let limits = &state.limits;
        if !currency.eq_ignore_ascii_case(&limits.currency) {
            // Not comparable; the card always asks, and the per-payment limit can't vouch for it.
            return Ok(());
        }
        if amount > limits.per_payment {
            return Err(LimitRefusal::PerPayment(limits.per_payment));
        }
        let same = |payment: &&Payment| payment.currency.eq_ignore_ascii_case(&limits.currency);
        let spent_today: i64 = state
            .payments
            .iter()
            .filter(same)
            .filter(|payment| Self::committed(payment, now) && now - payment.created_ms < DAY_MS)
            .map(|payment| payment.amount)
            .sum();
        if spent_today + amount > limits.per_day {
            return Err(LimitRefusal::PerDay {
                limit: limits.per_day,
                spent: spent_today,
            });
        }
        if let Some(errand) = errand {
            let spent: i64 = state
                .payments
                .iter()
                .filter(same)
                .filter(|payment| payment.errand.as_deref() == Some(errand))
                .filter(|payment| Self::committed(payment, now))
                .map(|payment| payment.amount)
                .sum();
            if spent + amount > limits.per_errand {
                return Err(LimitRefusal::PerErrand {
                    limit: limits.per_errand,
                    spent,
                });
            }
        }
        Ok(())
    }

    pub async fn add(&self, payment: Payment) -> Payment {
        let mut state = self.state.lock().await;
        state.payments.push(payment.clone());
        self.save(&state);
        payment
    }

    pub async fn get(&self, id: &str) -> Option<Payment> {
        self.state
            .lock()
            .await
            .payments
            .iter()
            .find(|payment| payment.id == id)
            .cloned()
    }

    pub async fn update(&self, id: &str, change: impl FnOnce(&mut Payment)) -> Option<Payment> {
        let mut state = self.state.lock().await;
        let payment = state.payments.iter_mut().find(|payment| payment.id == id)?;
        change(payment);
        if payment.status != PaymentStatus::Approved {
            payment.approved_until_ms = None;
        }
        let payment = payment.clone();
        self.save(&state);
        Some(payment)
    }

    /// The approved payment whose window covers this session on this site, if any.
    pub async fn approved_for(&self, session: &str, site: &str, now: i64) -> Option<Payment> {
        self.state
            .lock()
            .await
            .payments
            .iter()
            .find(|payment| {
                payment.status == PaymentStatus::Approved
                    && payment.session == session
                    && payment.approved_until_ms.is_some_and(|until| until > now)
                    && (site_matches(&payment.site, site) || site_matches(site, &payment.site))
            })
            .cloned()
    }

    /// Lets the shop's pay button through once for an approved payment: the first press inside
    /// the window passes, any later press asks the person again.
    pub async fn take_press(&self, session: &str, site: &str, now: i64) -> Option<String> {
        let mut state = self.state.lock().await;
        let payment = state.payments.iter_mut().find(|payment| {
            payment.status == PaymentStatus::Approved
                && !payment.pressed
                && payment.session == session
                && payment.approved_until_ms.is_some_and(|until| until > now)
                && (site_matches(&payment.site, site) || site_matches(site, &payment.site))
        })?;
        payment.pressed = true;
        let id = payment.id.clone();
        self.save(&state);
        Some(id)
    }

    /// Decides an agent's call to upstream's `payment_cards` tool. Listing cards is fine (metadata
    /// only). Adding a card, or filling one the agent typed, would put card data through the
    /// model, so it is refused. Filling a saved card is allowed only for the approved card inside
    /// an approved payment's window.
    pub async fn wallet_guard(
        &self,
        args: &Value,
        session: &str,
        site: Option<&str>,
    ) -> Result<(), String> {
        let action = args.get("action").and_then(Value::as_str).unwrap_or("list");
        match action {
            "list" => Ok(()),
            "add" => Err("Cards are added by the person in the browser's card settings, never by an agent. Ask with juno_ask kind \"permission\" if no card is saved.".into()),
            "fill" => {
                let Some(card) = args.get("cardId").and_then(Value::as_str) else {
                    return Err("Only saved cards can be filled, and only after the person approves the payment with juno_pay request. Never type card details.".into());
                };
                let Some(site) = site else {
                    return Err("No page to pay on.".into());
                };
                match self.approved_for(session, site, now_ms()).await {
                    Some(payment) if payment.card_id == card => Ok(()),
                    Some(_) => Err("That isn't the card the person approved for this payment.".into()),
                    None => Err("No approved payment for this page. Ask with juno_pay request first; Juno fills the card once the person approves.".into()),
                }
            }
            _ => Ok(()),
        }
    }
}


/// Device sync (`sync.rs`): the whole document out, and a merged one back in.
impl Payments {
    pub(super) async fn sync_export(&self) -> serde_json::Value {
        serde_json::to_value(&*self.state.lock().await).unwrap_or_default()
    }

    pub(super) async fn sync_import(&self, value: serde_json::Value) -> anyhow::Result<()> {
        anyhow::ensure!(self.key.is_some(), "payments key unavailable");
        let next: Ledger = serde_json::from_value(value)?;
        let mut state = self.state.lock().await;
        self.save(&next);
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payment(id: &str, amount: i64, status: PaymentStatus, errand: Option<&str>) -> Payment {
        Payment {
            id: id.into(),
            site: "lazada.sg".into(),
            merchant: "Lazada".into(),
            amount,
            currency: "SGD".into(),
            items: vec!["USB-C dock".into()],
            card_id: "card-1".into(),
            card_label: "Visa ·· 4242".into(),
            agent: "Claude".into(),
            session: "s1".into(),
            errand: errand.map(str::to_string),
            status,
            created_ms: now_ms(),
            approved_until_ms: (status == PaymentStatus::Approved)
                .then(|| now_ms() + PAY_WINDOW_MS),
            total_on_page: true,
            receipt: vec![],
            item: None,
            pressed: false,
        }
    }

    #[test]
    fn amounts_parse_format_and_are_found_on_the_page() {
        assert_eq!(parse_amount("42.90"), Some(4290));
        assert_eq!(parse_amount("S$1,042.9"), Some(104_290));
        assert_eq!(parse_amount("15"), Some(1500));
        assert_eq!(parse_amount("1.234"), None);
        assert_eq!(parse_amount("0"), None);
        assert_eq!(format_amount(4290, "SGD"), "S$42.90");
        assert_eq!(format_amount(4290, "MYR"), "MYR 42.90");
        assert!(total_on_page("Total: S$1,042.90 incl. GST", 104_290));
        assert!(total_on_page("Order total 42.90", 4290));
        assert!(!total_on_page("Order total 42.99", 4290));
    }

    #[tokio::test]
    async fn limits_count_paid_and_live_approvals_only() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let payments = Payments::open(JsonStore::at(dir.path().to_path_buf()));
        let now = now_ms();
        assert_eq!(
            payments.check_limits(150_00, "SGD", None, now).await,
            Err(LimitRefusal::PerPayment(100_00))
        );
        payments
            .add(payment("p1", 90_00, PaymentStatus::Paid, Some("e1")))
            .await;
        payments
            .add(payment("p2", 90_00, PaymentStatus::Declined, Some("e1")))
            .await;
        payments
            .add(payment("p3", 50_00, PaymentStatus::Approved, Some("e2")))
            .await;
        assert_eq!(
            payments.check_limits(80_00, "SGD", None, now).await,
            Err(LimitRefusal::PerDay {
                limit: 200_00,
                spent: 140_00
            })
        );
        assert_eq!(
            payments.check_limits(60_00, "SGD", Some("e1"), now).await,
            Ok(())
        );
        payments
            .set_limits(Limits {
                per_errand: 100_00,
                ..Limits::default()
            })
            .await;
        assert!(matches!(
            payments.check_limits(20_00, "SGD", Some("e1"), now).await,
            Err(LimitRefusal::PerErrand { .. })
        ));
        // Another currency isn't comparable: no limit vouches for it, but it isn't refused here.
        assert_eq!(
            payments.check_limits(500_00, "MYR", None, now).await,
            Ok(())
        );
        let raw = std::fs::read(dir.path().join(PAYMENTS_FILE))?;
        assert!(
            !String::from_utf8_lossy(&raw).contains("Lazada"),
            "payments must be sealed"
        );
        Ok(())
    }

    #[tokio::test]
    async fn agents_never_add_or_type_cards_and_fill_only_inside_an_approval() -> anyhow::Result<()>
    {
        let dir = tempfile::tempdir()?;
        let payments = Payments::open(JsonStore::at(dir.path().to_path_buf()));
        let list = serde_json::json!({"action": "list"});
        let add = serde_json::json!({"action": "add", "card": {"number": "4242"}});
        let typed = serde_json::json!({"action": "fill", "page": 1, "card": {"number": "4242"}});
        let saved = serde_json::json!({"action": "fill", "page": 1, "cardId": "card-1"});
        let other = serde_json::json!({"action": "fill", "page": 1, "cardId": "card-2"});
        assert!(
            payments
                .wallet_guard(&list, "s1", Some("lazada.sg"))
                .await
                .is_ok()
        );
        assert!(
            payments
                .wallet_guard(&add, "s1", Some("lazada.sg"))
                .await
                .is_err()
        );
        assert!(
            payments
                .wallet_guard(&typed, "s1", Some("lazada.sg"))
                .await
                .is_err()
        );
        assert!(
            payments
                .wallet_guard(&saved, "s1", Some("lazada.sg"))
                .await
                .is_err()
        );
        payments
            .add(payment("p1", 42_90, PaymentStatus::Approved, None))
            .await;
        assert!(
            payments
                .wallet_guard(&saved, "s1", Some("checkout.lazada.sg"))
                .await
                .is_ok()
        );
        assert!(
            payments
                .wallet_guard(&other, "s1", Some("lazada.sg"))
                .await
                .is_err()
        );
        assert!(
            payments
                .wallet_guard(&saved, "s2", Some("lazada.sg"))
                .await
                .is_err()
        );
        assert!(
            payments
                .wallet_guard(&saved, "s1", Some("shopee.sg"))
                .await
                .is_err()
        );
        assert!(
            payments
                .take_press("s2", "lazada.sg", now_ms())
                .await
                .is_none()
        );
        assert_eq!(
            payments
                .take_press("s1", "lazada.sg", now_ms())
                .await
                .as_deref(),
            Some("p1")
        );
        assert!(
            payments
                .take_press("s1", "lazada.sg", now_ms())
                .await
                .is_none()
        );
        payments
            .update("p1", |payment| payment.status = PaymentStatus::Paid)
            .await;
        assert!(
            payments
                .wallet_guard(&saved, "s1", Some("lazada.sg"))
                .await
                .is_err()
        );
        Ok(())
    }
}
