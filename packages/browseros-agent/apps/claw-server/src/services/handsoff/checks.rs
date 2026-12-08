//! No dead ends: bot checks, refusals and rate limits become Allow items, never errors.
//!
//! After a call that can land on a new page (navigate, act, tabs), the `handsoff-checks` effect
//! (`api/mcp/effects/handsoff_checks.rs`)
//! looks at where the page ended up. A known check page (Cloudflare, Turnstile, reCAPTCHA,
//! hCaptcha, "verify you are human") opens a **Check** item; an HTTP 403, 429 or 451 that is not a
//! check opens an **Access** item. The agent's result gets a short note saying the page is waiting
//! on the person, so it does not retry in a loop or try to get round it.
//!
//! While such an item is open, the gate holds page-changing calls on that page
//! (`hold_while_waiting` in the same effect module). It watches the page itself: once the check page is gone (the person
//! did the check in the take-over panel), the browser clears the item and the held call runs, so
//! the agent resumes from the same step without anyone pressing "Done".
//!
//! A check can also sit half way down an ordinary page (a reCAPTCHA box on step 2 of an
//! application form), leaving the title and address alone. [`probe_embedded`] looks for a
//! visible widget of that kind and where it is, so the item can point at the exact box and the
//! browser can tell when its response field fills in (the person passed it).
//!
//! Nothing here answers a check. Paid solver services stay off in this build.

use super::{
    Handsoff,
    allow::{ItemKind, ItemTarget, OpenItem, Remember},
    audit::{AuditEvent, AuditRecord},
    store::site_of,
};
use browseros_core::{PageJs, ProtocolSession};
use serde::Deserialize;
use std::{sync::LazyLock, time::Duration};

/// The read-only probe for an embedded check widget; see `embedded_check.js`.
const EMBEDDED_PROBE: &str = include_str!("embedded_check.js");

/// A visible check widget inside an otherwise ordinary page.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Embedded {
    pub vendor: String,
    /// Where the widget is, for the spotlight.
    pub css: String,
    pub hint: String,
    /// The widget's response field is filled: the person did it.
    pub passed: bool,
}

impl Embedded {
    #[must_use]
    pub fn target(&self) -> ItemTarget {
        ItemTarget {
            role: "checkbox".into(),
            name: self.hint.clone(),
            node: None,
            css: Some(self.css.clone()),
            hint: self.hint.clone(),
        }
    }
}

/// Looks for an embedded check in the page. A probe that fails (page navigating, isolated world
/// refused) reports nothing rather than failing the agent's call.
pub async fn probe_embedded(session: &ProtocolSession) -> Option<Embedded> {
    PageJs::isolated(session)
        .timeout(Duration::from_secs(2))
        .eval::<Option<Embedded>>(EMBEDDED_PROBE)
        .await
        .ok()
        .flatten()
}

/// Where a page landed, for opening an item about it.
#[derive(Clone, Debug, Default)]
pub struct Landed<'a> {
    pub session: &'a str,
    pub agent: &'a str,
    pub page: u32,
    pub url: &'a str,
    pub title: &'a str,
    pub tab_id: Option<i64>,
    pub target: Option<ItemTarget>,
}

static CHECK_TITLE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?i)(just a moment|attention required|verify (that )?you are (a )?human|are you a robot|security check|checking your browser|human verification|ddos-guard|please verify|bot (check|detection)|captcha)",
    )
    .unwrap_or_else(|_| unreachable!())
});
static CHECK_URL: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)(/cdn-cgi/challenge-platform|challenges\.cloudflare\.com|/captcha|/sorry/index|__cf_chl)")
        .unwrap_or_else(|_| unreachable!())
});

/// What a landed page needs from the person, if anything.
#[must_use]
pub fn detect(title: &str, url: &str, status: Option<u64>) -> Option<ItemKind> {
    if CHECK_TITLE.is_match(title) || CHECK_URL.is_match(url) {
        return Some(ItemKind::Check);
    }
    match status {
        Some(403 | 429 | 451) => Some(ItemKind::Access),
        _ => None,
    }
}

/// A friendly name for a site: "boards.greenhouse.io" -> "Greenhouse".
#[must_use]
pub fn site_name(site: &str) -> String {
    // Job sites are named by the system people know them by, not their host.
    const KNOWN: [(&str, &str); 9] = [
        ("myworkdayjobs.com", "Workday"),
        ("workday.com", "Workday"),
        ("greenhouse.io", "Greenhouse"),
        ("lever.co", "Lever"),
        ("ashbyhq.com", "Ashby"),
        ("icims.com", "iCIMS"),
        ("smartrecruiters.com", "SmartRecruiters"),
        ("successfactors.com", "SuccessFactors"),
        ("linkedin.com", "LinkedIn"),
    ];
    if let Some((_, name)) = KNOWN
        .iter()
        .find(|(host, _)| super::store::site_matches(host, site))
    {
        return (*name).to_string();
    }
    let parts: Vec<&str> = site.split('.').collect();
    let core = if parts.len() >= 2 {
        // "co.uk"-style endings keep the part before them.
        let second_last = parts[parts.len() - 2];
        if ["co", "com", "org", "gov", "ac"].contains(&second_last) && parts.len() >= 3 {
            parts[parts.len() - 3]
        } else {
            second_last
        }
    } else {
        site
    };
    let mut chars = core.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => site.to_string(),
    }
}

fn headline(kind: ItemKind, site: &str) -> String {
    let name = site_name(site);
    match kind {
        ItemKind::Check => format!("{name} wants to check you're human"),
        ItemKind::Access => format!("{name} isn't letting the agent in right now"),
        ItemKind::SignIn => format!("Sign in to {name} to continue"),
        _ => format!("{name} needs you"),
    }
}

/// Opens (or joins) the Allow item for a page that landed on a check or a refusal.
pub async fn open_for_page(handsoff: &Handsoff, kind: ItemKind, at: Landed<'_>) -> String {
    let Landed {
        session,
        agent,
        page,
        url,
        title,
        tab_id,
        target,
    } = at;
    let site = site_of(url).unwrap_or_else(|| "this site".into());
    let errand = handsoff.errand_for_session(session).await;
    let (item, created) = handsoff
        .inbox
        .open(OpenItem {
            kind: Some(kind),
            // One item per site and kind: two agents stuck on the same check share it.
            fingerprint: format!("{kind:?}:{site}"),
            headline: headline(kind, &site),
            detail: Some(match kind {
                ItemKind::Check => {
                    "Do the check in the page; the agent carries on by itself once it clears."
                        .into()
                }
                _ => "Try later, use another source, or open it yourself.".into(),
            }),
            site: Some(site.clone()),
            errand: errand.clone(),
            agent: agent.to_string(),
            session: session.to_string(),
            page: Some(page),
            browser_tab_id: tab_id,
            url: Some(url.to_string()),
            title: Some(title.to_string()),
            target,
            remember_options: if kind == ItemKind::Access {
                vec![Remember::Once]
            } else {
                Vec::new()
            },
            ..OpenItem::default()
        })
        .await;
    if created {
        let mut record = AuditRecord::new(AuditEvent::ItemOpened, item.headline.clone(), "browser");
        record.site = Some(site);
        record.agent = Some(agent.to_string());
        record.session = Some(session.to_string());
        record.errand = errand;
        record.item = Some(item.id.clone());
        handsoff.audit.record(&record);
    }
    item.id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_check_pages_and_refusals_are_recognised() {
        assert_eq!(
            detect("Just a moment...", "https://x.com", Some(403)),
            Some(ItemKind::Check)
        );
        assert_eq!(
            detect("Attention Required! | Cloudflare", "https://x.com", None),
            Some(ItemKind::Check)
        );
        assert_eq!(
            detect("x", "https://x.com/cdn-cgi/challenge-platform/h/b", None),
            Some(ItemKind::Check)
        );
        assert_eq!(
            detect("Forbidden", "https://x.com", Some(403)),
            Some(ItemKind::Access)
        );
        assert_eq!(
            detect("Too many", "https://x.com", Some(429)),
            Some(ItemKind::Access)
        );
        assert_eq!(detect("Jobs at Acme", "https://x.com", Some(200)), None);
        assert_eq!(detect("Not found", "https://x.com", Some(404)), None);
    }

    #[test]
    fn headlines_say_what_is_needed_not_what_broke() {
        for kind in [ItemKind::Check, ItemKind::Access, ItemKind::SignIn] {
            let text = headline(kind, "boards.greenhouse.io").to_ascii_lowercase();
            for word in ["blocked", "failed", "error"] {
                assert!(!text.contains(word), "{text}");
            }
        }
        assert_eq!(
            headline(ItemKind::Check, "boards.greenhouse.io"),
            "Greenhouse wants to check you're human"
        );
        assert_eq!(site_name("grab.wd3.myworkdayjobs.com"), "Workday");
        assert_eq!(site_name("jobs.example.co.uk"), "Example");
    }
}
