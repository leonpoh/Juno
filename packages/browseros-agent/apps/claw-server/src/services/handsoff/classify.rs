//! The irreversible-action classifier: tells a "Pay" or "Submit" click from a "Next" click.
//!
//! The consent gate asks this module what kind of action a page-changing call is, then asks the
//! standing rules what to do about that kind. Classification is deliberately conservative: when a
//! call is opaque (a script, raw CDP, a key press that may submit a form) it is classed as the most
//! serious action the page currently offers, so a script can never do quietly what a click on the
//! same page would have had to ask for.

use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// What an action does, in the person's terms. The serialized names are what rules store.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    /// Looking only: snapshots, reads, screenshots.
    Read,
    /// Opening a page.
    Navigate,
    /// Typing, choosing options, ticking boxes: nothing sent yet.
    Fill,
    AddToCart,
    /// A page-changing script or raw CDP call on a page with nothing irreversible on it.
    Script,
    /// Sending a file to a site.
    ShareFile,
    CreateAccount,
    /// Submitting a form that books, applies, orders or sends.
    Submit,
    /// Changing account settings, passwords or recovery details.
    ChangeAccount,
    /// Deleting or closing anything.
    Delete,
    /// Paying or placing an order.
    Pay,
}

impl ActionKind {
    pub const ALL: [ActionKind; 11] = [
        Self::Read,
        Self::Navigate,
        Self::Fill,
        Self::AddToCart,
        Self::Script,
        Self::ShareFile,
        Self::CreateAccount,
        Self::Submit,
        Self::ChangeAccount,
        Self::Delete,
        Self::Pay,
    ];

    /// True for steps that cannot be taken back once done. These are the ones approval cards
    /// warn about ("This can't be undone").
    #[must_use]
    pub fn irreversible(self) -> bool {
        matches!(
            self,
            Self::CreateAccount
                | Self::Submit
                | Self::ChangeAccount
                | Self::Delete
                | Self::Pay
                | Self::ShareFile
        )
    }

    /// How serious the action is, used to pick the strongest action on a page for opaque calls.
    #[must_use]
    pub fn severity(self) -> u8 {
        match self {
            Self::Read => 0,
            Self::Navigate => 1,
            Self::Fill => 2,
            Self::AddToCart => 3,
            Self::Script => 4,
            Self::ShareFile => 5,
            Self::CreateAccount => 6,
            Self::Submit => 7,
            Self::ChangeAccount => 8,
            Self::Delete => 9,
            Self::Pay => 10,
        }
    }

    /// Plain words for cards and the ledger.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Read => "Read pages",
            Self::Navigate => "Open pages",
            Self::Fill => "Fill in forms",
            Self::AddToCart => "Add to cart",
            Self::Script => "Run scripts on pages",
            Self::ShareFile => "Share files",
            Self::CreateAccount => "Create an account",
            Self::Submit => "Submit (book, apply, order, send)",
            Self::ChangeAccount => "Change account settings or passwords",
            Self::Delete => "Delete or close anything",
            Self::Pay => "Pay or place an order",
        }
    }

    #[must_use]
    pub fn verb(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Navigate => "open",
            Self::Fill => "fill in",
            Self::AddToCart => "add to cart",
            Self::Script => "run a script on",
            Self::ShareFile => "share a file with",
            Self::CreateAccount => "create an account on",
            Self::Submit => "submit on",
            Self::ChangeAccount => "change account settings on",
            Self::Delete => "delete something on",
            Self::Pay => "pay on",
        }
    }
}

/// A control the page currently shows, from the last snapshot's refs.
#[derive(Clone, Debug)]
pub struct PageControl {
    pub role: String,
    pub name: String,
}

/// Everything the classifier looks at for one call. Built by the gate from the tool's arguments,
/// the target element's role and accessible name, and the controls on the page.
#[derive(Clone, Debug, Default)]
pub struct ActionInput {
    /// The MCP tool or script primitive, e.g. `act`, `navigate`, `input.click`, `cdp:Input.dispatchKeyEvent`.
    pub tool: String,
    /// For `act`: click, fill, press, ...
    pub act_kind: Option<String>,
    pub target: Option<PageControl>,
    /// For key presses: the key.
    pub key: Option<String>,
    /// For `evaluate_in_page` and raw `Runtime.evaluate`: the script text.
    pub script: Option<String>,
    pub page_controls: Vec<PageControl>,
}

static PAY: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?i)\b(pay( now)?|place (your |my )?order|complete (purchase|order|payment)|buy( it)? now|purchase|confirm (and pay|payment|purchase|order)|subscribe now|start (my |your )?(free )?trial|checkout and pay)\b",
    )
    .unwrap_or_else(|_| unreachable!())
});
static DELETE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?i)\b(delete|remove (my |your )?account|close (my |your )?account|deactivate|cancel (my |your )?(subscription|membership|plan|account)|permanently)\b",
    )
    .unwrap_or_else(|_| unreachable!())
});
static CHANGE_ACCOUNT: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?i)\b((change|update|reset|save) (my |your )?(password|email|phone|recovery|security)|two[- ]factor|2fa|recovery (email|phone|codes?))\b",
    )
    .unwrap_or_else(|_| unreachable!())
});
static CREATE_ACCOUNT: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?i)\b(sign ?up|create (an |my |your )?account|register|join now|create profile)\b",
    )
    .unwrap_or_else(|_| unreachable!())
});
static SUBMIT: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?i)^\s*(submit|send|apply|book|reserve|confirm|finish|post|publish|request|complete application|send application|submit application)\b",
    )
    .unwrap_or_else(|_| unreachable!())
});
/// Words that make a "submit-looking" control ordinary: filters, coupons, searches.
static NOT_SUBMIT: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)\b(filters?|coupon|promo|code|search|sort|preferences)\b")
        .unwrap_or_else(|_| unreachable!())
});
static ADD_TO_CART: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)\badd to (cart|bag|basket|trolley)\b")
        .unwrap_or_else(|_| unreachable!())
});
/// Script text that sends a form or a request.
static SCRIPT_SENDS: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r#"(?i)(\.submit\s*\(|requestSubmit|method\s*:\s*['"](post|put|delete|patch)['"]|sendBeacon|XMLHttpRequest|\.click\s*\()"#,
    )
    .unwrap_or_else(|_| unreachable!())
});

const CLICKABLE_ROLES: [&str; 6] = ["button", "link", "menuitem", "tab", "option", "generic"];

/// Classifies a control by its accessible name. Only clickable roles count: a heading reading
/// "Delete your account" is not a delete button.
#[must_use]
pub fn classify_control(control: &PageControl) -> ActionKind {
    let role = control.role.to_ascii_lowercase();
    if !CLICKABLE_ROLES.contains(&role.as_str()) && !role.is_empty() {
        return ActionKind::Fill;
    }
    let name = control.name.trim();
    if name.is_empty() {
        return ActionKind::Fill;
    }
    if PAY.is_match(name) {
        ActionKind::Pay
    } else if DELETE.is_match(name) {
        ActionKind::Delete
    } else if CHANGE_ACCOUNT.is_match(name) {
        ActionKind::ChangeAccount
    } else if CREATE_ACCOUNT.is_match(name) {
        ActionKind::CreateAccount
    } else if SUBMIT.is_match(name) && !NOT_SUBMIT.is_match(name) {
        ActionKind::Submit
    } else if ADD_TO_CART.is_match(name) {
        ActionKind::AddToCart
    } else {
        ActionKind::Fill
    }
}

/// The most serious irreversible action any control on the page offers, if any.
#[must_use]
pub fn strongest_on_page(controls: &[PageControl]) -> Option<ActionKind> {
    controls
        .iter()
        .map(classify_control)
        .filter(|kind| kind.irreversible())
        .max_by_key(|kind| kind.severity())
}

/// Classifies one call. See the module docs for why opaque calls take the page's strongest action.
#[must_use]
pub fn classify(input: &ActionInput) -> ActionKind {
    let tool = input.tool.as_str();
    let opaque = || {
        let from_script = input
            .script
            .as_deref()
            .filter(|script| SCRIPT_SENDS.is_match(script))
            .map(|_| ActionKind::Submit);
        let on_page = strongest_on_page(&input.page_controls);
        [from_script, on_page]
            .into_iter()
            .flatten()
            .max_by_key(|kind| kind.severity())
            .unwrap_or(ActionKind::Script)
    };
    match tool {
        "snapshot" | "diff" | "read" | "grep" | "screenshot" | "pdf" | "wait" | "history" => {
            ActionKind::Read
        }
        "navigate" | "nav.goto" | "nav.back" | "nav.forward" | "nav.reload" | "tabs" => {
            ActionKind::Navigate
        }
        "upload" | "tool:upload" => ActionKind::ShareFile,
        "evaluate_in_page" | "tool:evaluate_in_page" => opaque(),
        "act" | "tool:act" | "input.click" | "input.press" | "input.fill" | "input.type"
        | "input.insertText" | "input.selectOption" | "input.hover" | "input.scroll" => {
            let kind = input
                .act_kind
                .as_deref()
                .unwrap_or_else(|| tool.trim_start_matches("input."));
            match kind {
                "click" | "click_at" | "dialog_accept" => input
                    .target
                    .as_ref()
                    .map(classify_control)
                    // A click by coordinates or on an unknown ref is opaque.
                    .unwrap_or_else(opaque),
                "press" => {
                    let key = input.key.as_deref().unwrap_or_default();
                    // Enter or Space can submit a form or press the focused button.
                    if key.eq_ignore_ascii_case("enter")
                        || key.eq_ignore_ascii_case("space")
                        || key == " "
                    {
                        strongest_on_page(&input.page_controls).unwrap_or(ActionKind::Fill)
                    } else {
                        ActionKind::Fill
                    }
                }
                "hover" | "hover_at" | "focus" | "scroll" | "dialog_dismiss" => ActionKind::Read,
                _ => ActionKind::Fill,
            }
        }
        other if other.starts_with("cdp:") => {
            let method = &other[4..];
            if method.starts_with("Page.navigate") {
                ActionKind::Navigate
            } else if method.starts_with("DOM.setFileInputFiles") {
                ActionKind::ShareFile
            } else {
                opaque()
            }
        }
        _ => opaque(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button(name: &str) -> PageControl {
        PageControl {
            role: "button".into(),
            name: name.into(),
        }
    }

    fn click(name: &str) -> ActionKind {
        classify(&ActionInput {
            tool: "act".into(),
            act_kind: Some("click".into()),
            target: Some(button(name)),
            ..ActionInput::default()
        })
    }

    #[test]
    fn tells_irreversible_clicks_from_ordinary_ones() {
        assert_eq!(click("Pay now"), ActionKind::Pay);
        assert_eq!(click("Place order"), ActionKind::Pay);
        assert_eq!(click("Submit application"), ActionKind::Submit);
        assert_eq!(click("Apply"), ActionKind::Submit);
        assert_eq!(click("Book now"), ActionKind::Submit);
        assert_eq!(click("Create account"), ActionKind::CreateAccount);
        assert_eq!(click("Sign up"), ActionKind::CreateAccount);
        assert_eq!(click("Delete account"), ActionKind::Delete);
        assert_eq!(click("Change password"), ActionKind::ChangeAccount);
        assert_eq!(click("Add to cart"), ActionKind::AddToCart);
        assert_eq!(click("Next"), ActionKind::Fill);
        assert_eq!(click("Continue"), ActionKind::Fill);
        assert_eq!(click("Apply filters"), ActionKind::Fill);
        assert_eq!(click("Apply coupon"), ActionKind::Fill);
    }

    #[test]
    fn non_clickable_roles_never_count() {
        let heading = PageControl {
            role: "heading".into(),
            name: "Delete your account".into(),
        };
        assert_eq!(classify_control(&heading), ActionKind::Fill);
    }

    #[test]
    fn opaque_calls_take_the_strongest_action_on_the_page() {
        let controls = vec![button("Back"), button("Place order"), button("Submit")];
        let script = ActionInput {
            tool: "evaluate_in_page".into(),
            script: Some("document.title".into()),
            page_controls: controls.clone(),
            ..ActionInput::default()
        };
        assert_eq!(classify(&script), ActionKind::Pay);
        let cdp = ActionInput {
            tool: "cdp:Input.dispatchMouseEvent".into(),
            page_controls: controls.clone(),
            ..ActionInput::default()
        };
        assert_eq!(classify(&cdp), ActionKind::Pay);
        let enter = ActionInput {
            tool: "act".into(),
            act_kind: Some("press".into()),
            key: Some("Enter".into()),
            page_controls: controls,
            ..ActionInput::default()
        };
        assert_eq!(classify(&enter), ActionKind::Pay);
        let click_at = ActionInput {
            tool: "act".into(),
            act_kind: Some("click_at".into()),
            page_controls: vec![button("Submit")],
            ..ActionInput::default()
        };
        assert_eq!(classify(&click_at), ActionKind::Submit);
    }

    #[test]
    fn scripts_that_send_are_submits_even_on_a_quiet_page() {
        let script = ActionInput {
            tool: "evaluate_in_page".into(),
            script: Some("document.querySelector('form').submit()".into()),
            ..ActionInput::default()
        };
        assert_eq!(classify(&script), ActionKind::Submit);
        let quiet = ActionInput {
            tool: "evaluate_in_page".into(),
            script: Some("document.title".into()),
            ..ActionInput::default()
        };
        assert_eq!(classify(&quiet), ActionKind::Script);
    }
}
