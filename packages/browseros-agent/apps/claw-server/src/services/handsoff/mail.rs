//! Email and one-time codes: what an agent reads in the person's mailbox, and what it sends.
//!
//! Three rules, all enforced here rather than left to the agent:
//!
//! - **Codes never reach the model.** Every browser result passes through [`mask`] (the
//!   `handsoff-codes` effect) before the agent sees it. A sign-in or verification code is cut out
//!   and kept in memory for that agent session, tagged with the sites its email mentions. The
//!   agent then calls `juno_code fill` on the site's page and Juno types the code itself, only on a
//!   site the email named. Codes are never written to disk, the audit log or the Inbox.
//! - **Replies are Updates.** An agent that finds a reply (an interview invite, a rejection)
//!   reports it with `juno_mail reply`; the person sees it in the Updates lane, and the job moves.
//! - **Nothing is sent as the person without their OK.** `juno_mail draft` puts the exact email on
//!   an Approve card. Approval lets that session press the mail site's Send once, and only if
//!   everything the agent typed on the page is part of the approved draft.
//!
//! ```text
//!   mailbox page ──read──▶ handsoff-codes effect ──mask──▶ agent sees "[code hidden by Juno]"
//!                                   │ keep (session, code, sites mentioned)
//!   sign-up page ◀──juno_code fill──┘ Juno types it; site must be one the email named
//! ```

use super::store::{now_ms, site_matches};
use std::{collections::HashMap, ops::Range, sync::LazyLock};
use tokio::sync::Mutex;

/// What the agent sees in place of a code.
pub const MASK: &str = "[code hidden by Juno]";
/// Codes are short-lived; so is Juno's copy.
pub const CODE_TTL_MS: i64 = 15 * 60 * 1000;
/// An approved draft must be sent within this window.
pub const SEND_WINDOW_MS: i64 = 30 * 60 * 1000;
/// How far around a code Juno looks for the site it belongs to.
const CONTEXT_CHARS: usize = 400;

/// Words that make a nearby number a one-time code. Alphanumeric codes ("K7PQ2X") only count
/// next to the strong words, so "Use promo SAVE20" is left alone.
static STRONG: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)\b(verification|verify|one[- ]time|otp|passcode|2fa|two[- ]factor|security code|login code|log-in code|sign[- ]in code|confirmation code|authentication|access code)\b")
        .unwrap_or_else(|_| unreachable!())
});
/// "code" or "PIN" alone, unless it is a postal, promo, job or phone code (group 1).
static WEAK: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)\b(?:(postal|zip|post|area|country|promo|promotional|discount|coupon|voucher|referral|gift|job|reference|ref|product|source|dress|qr|bar|phone|dial|tracking|course|class|booking)\s+)?(code|pin)s?\b")
        .unwrap_or_else(|_| unreachable!())
});
/// Code-shaped tokens: 4–8 digits, "123 456", "G-123456", or 6–8 capitals and digits.
static CANDIDATE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"\b(?:[A-Z]-\d{4,8}|\d{3}[ -]\d{3}|\d{4,8}|[A-Z0-9]{6,8})\b")
        .unwrap_or_else(|_| unreachable!())
});

/// A code found in text: where it is, the code itself, and its surroundings (for site matching).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundCode {
    pub range: Range<usize>,
    pub code: String,
    pub context: String,
}

/// Finds one-time codes in text by their wording, not their shape alone.
#[must_use]
pub fn find_codes(text: &str) -> Vec<FoundCode> {
    let strong: Vec<Range<usize>> = STRONG.find_iter(text).map(|m| m.range()).collect();
    let weak: Vec<Range<usize>> = WEAK
        .captures_iter(text)
        .filter(|caps| caps.get(1).is_none())
        .filter_map(|caps| caps.get(2).map(|m| m.range()))
        .collect();
    let near = |keywords: &[Range<usize>], at: &Range<usize>| {
        keywords.iter().any(|keyword| {
            (keyword.end <= at.start && at.start - keyword.end <= 80)
                || (keyword.start >= at.end && keyword.start - at.end <= 40)
        })
    };
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    for candidate in CANDIDATE.find_iter(text) {
        let range = candidate.range();
        let token = candidate.as_str();
        let digits = token.chars().filter(char::is_ascii_digit).count();
        let letters = token.chars().filter(char::is_ascii_alphabetic).count();
        if digits == 0 {
            continue;
        }
        // Snapshot node refs ("[1234]"), attributes ("id=123456"), money, percentages and
        // phone numbers are not codes.
        let before = range.start.checked_sub(1).map(|i| bytes[i]);
        let after = bytes.get(range.end).copied();
        if matches!(before, Some(b'[' | b'=' | b'$' | b'#' | b'+' | b'/')) {
            continue;
        }
        if matches!(after, Some(b']' | b'%' | b'/')) {
            continue;
        }
        if matches!(after, Some(b'.')) && bytes.get(range.end + 1).is_some_and(u8::is_ascii_digit) {
            continue;
        }
        // Years read as codes far too often.
        if token.len() == 4
            && let Ok(year) = token.parse::<u32>()
            && (1900..=2100).contains(&year)
        {
            continue;
        }
        let pure_digits =
            letters == 0 || (token.len() > 2 && token.as_bytes()[1] == b'-' && letters == 1);
        let is_code = if pure_digits {
            near(&strong, &range) || near(&weak, &range)
        } else {
            // Mixed capitals and digits: only next to strong wording, and with both kinds.
            letters >= 1 && digits >= 2 && near(&strong, &range)
        };
        if !is_code {
            continue;
        }
        let code: String = token.chars().filter(char::is_ascii_alphanumeric).collect();
        let code = code
            .strip_prefix(|c: char| c.is_ascii_uppercase())
            .filter(|_| token.as_bytes().get(1) == Some(&b'-'))
            .map_or(code.clone(), str::to_string);
        found.push(FoundCode {
            range: range.clone(),
            code,
            context: context_around(text, &range),
        });
    }
    found
}

fn context_around(text: &str, range: &Range<usize>) -> String {
    let mut start = range.start.saturating_sub(CONTEXT_CHARS);
    while !text.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (range.end + CONTEXT_CHARS).min(text.len());
    while !text.is_char_boundary(end) {
        end += 1;
    }
    text[start..end].to_lowercase()
}

/// Replaces every code in `text` with [`MASK`]; returns the masked text and the codes cut out.
#[must_use]
pub fn mask(text: &str) -> (String, Vec<FoundCode>) {
    let found = find_codes(text);
    if found.is_empty() {
        return (text.to_string(), found);
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for code in &found {
        out.push_str(&text[last..code.range.start]);
        out.push_str(MASK);
        last = code.range.end;
    }
    out.push_str(&text[last..]);
    (out, found)
}

/// Hosts that serve many employers, each under its own first path segment.
const SHARED_HOSTS: [&str; 6] = [
    "greenhouse.io",
    "lever.co",
    "ashbyhq.com",
    "smartrecruiters.com",
    "workable.com",
    "breezy.hr",
];

/// Names a site goes by in an email: "acme" for careers.acme.com.sg, plus the first path
/// segment on shared hosts ("acme" for boards.greenhouse.io/acme).
#[must_use]
pub fn site_keys(url_or_host: &str) -> Vec<String> {
    let (host, path) = match url::Url::parse(url_or_host) {
        Ok(url) => (
            url.host_str().unwrap_or_default().to_ascii_lowercase(),
            url.path_segments()
                .and_then(|mut segments| segments.next().map(str::to_ascii_lowercase)),
        ),
        Err(_) => (url_or_host.to_ascii_lowercase(), None),
    };
    let labels: Vec<&str> = host.split('.').filter(|label| !label.is_empty()).collect();
    let mut keys = Vec::new();
    if labels.len() >= 2 {
        let second = labels[labels.len() - 2];
        let generic = ["com", "co", "org", "net", "gov", "edu", "ac"].contains(&second)
            && labels[labels.len() - 1].len() == 2;
        let key = if generic && labels.len() >= 3 {
            labels[labels.len() - 3]
        } else {
            second
        };
        keys.push(key.to_string());
    }
    // On shared hosting (an ATS serving many employers) the employer is the first path segment.
    let shared = SHARED_HOSTS
        .iter()
        .any(|shared| super::store::site_matches(shared, &host));
    if shared
        && let Some(segment) = path
        && segment.len() >= 3
        && segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        keys.push(segment);
    }
    keys.retain(|key| key.len() >= 3);
    keys.dedup();
    keys
}

/// A code Juno is holding for an agent session.
#[derive(Clone, Debug)]
struct HeldCode {
    code: String,
    /// Lower-cased text around the code, to match the site it was sent by.
    context: String,
    /// Where it was read (the mailbox), which never counts as the code's site.
    read_on: Option<String>,
    at_ms: i64,
}

/// An email draft the person approved, waiting for its one Send.
#[derive(Clone, Debug)]
pub struct ApprovedDraft {
    pub id: String,
    pub session: String,
    pub site: String,
    pub to: String,
    pub subject: String,
    pub body: String,
    pub until_ms: i64,
}

impl ApprovedDraft {
    /// True when `typed` is part of what the person approved (spacing and case aside).
    fn covers(&self, typed: &str) -> bool {
        let squash = |text: &str| {
            text.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        let typed = squash(typed);
        typed.is_empty()
            || [&self.to, &self.subject, &self.body]
                .iter()
                .any(|part| squash(part).contains(&typed))
    }
}

/// In-memory state for codes and approved drafts. Nothing here is persisted: a restart drops
/// held codes (they expire anyway) and unsent approvals (the agent asks again).
#[derive(Default)]
pub struct Mail {
    codes: Mutex<HashMap<String, Vec<HeldCode>>>,
    drafts: Mutex<Vec<ApprovedDraft>>,
}

/// Why `juno_code fill` found nothing to use.
#[derive(Debug, PartialEq, Eq)]
pub enum NoCode {
    /// No code read in this session recently.
    NoneSeen,
    /// Codes were read, but none of their emails named this site.
    NotForThisSite,
}

impl Mail {
    /// Keeps codes cut out of a browser result for this session.
    pub async fn hold(&self, session: &str, read_on: Option<String>, found: Vec<FoundCode>) {
        if found.is_empty() {
            return;
        }
        let now = now_ms();
        let mut codes = self.codes.lock().await;
        let held = codes.entry(session.to_string()).or_default();
        held.retain(|code| now - code.at_ms < CODE_TTL_MS);
        for code in found {
            held.retain(|existing| existing.code != code.code);
            held.push(HeldCode {
                code: code.code,
                context: code.context,
                read_on: read_on.clone(),
                at_ms: now,
            });
        }
    }

    /// The newest code this session read whose email named `page_url`'s site. The code is
    /// handed out once: filling it again needs a fresh read.
    pub async fn take_code_for(&self, session: &str, page_url: &str) -> Result<String, NoCode> {
        let now = now_ms();
        let keys = site_keys(page_url);
        let page_site = super::store::site_of(page_url).unwrap_or_default();
        let mut codes = self.codes.lock().await;
        let Some(held) = codes.get_mut(session) else {
            return Err(NoCode::NoneSeen);
        };
        held.retain(|code| now - code.at_ms < CODE_TTL_MS);
        if held.is_empty() {
            return Err(NoCode::NoneSeen);
        }
        let position = held.iter().rposition(|code| {
            // A code shown on the very page it's typed into (or one read on the mailbox for the
            // mailbox itself) is not proof of where it came from; the email must name the site.
            let read_here = code
                .read_on
                .as_deref()
                .is_some_and(|read_on| site_matches(read_on, &page_site));
            !read_here && keys.iter().any(|key| code.context.contains(key.as_str()))
        });
        match position {
            Some(index) => Ok(held.remove(index).code),
            None => Err(NoCode::NotForThisSite),
        }
    }

    pub async fn approve_draft(&self, draft: ApprovedDraft) {
        let mut drafts = self.drafts.lock().await;
        drafts.retain(|existing| existing.id != draft.id);
        drafts.push(draft);
    }

    /// Lets one Send through on `site` for `session` if an approved draft covers everything the
    /// agent typed on the page. Uses the draft up.
    pub async fn take_send(
        &self,
        session: &str,
        site: &str,
        typed: &[String],
        now: i64,
    ) -> Option<ApprovedDraft> {
        let mut drafts = self.drafts.lock().await;
        drafts.retain(|draft| draft.until_ms > now);
        let index = drafts.iter().position(|draft| {
            draft.session == session
                && (site_matches(&draft.site, site) || site_matches(site, &draft.site))
                && typed.iter().all(|value| draft.covers(value))
        })?;
        Some(drafts.remove(index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(text: &str) -> Vec<String> {
        find_codes(text).into_iter().map(|code| code.code).collect()
    }

    #[test]
    fn sign_in_and_verification_codes_are_found() {
        assert_eq!(
            codes("Your Workday verification code is 482913."),
            ["482913"]
        );
        assert_eq!(
            codes("G-731904 is your Google verification code."),
            ["731904"]
        );
        assert_eq!(codes("Use 4821 as your login code"), ["4821"]);
        assert_eq!(codes("Your one-time passcode: 902 113"), ["902113"]);
        assert_eq!(
            codes("Security code K7PQ2X expires in 10 minutes"),
            ["K7PQ2X"]
        );
        assert_eq!(
            codes(r#"[41] StaticText "Enter this code to confirm: 553201""#),
            ["553201"]
        );
    }

    #[test]
    fn numbers_that_are_not_codes_are_left_alone() {
        for text in [
            "Postal code 018956, Singapore",
            "Use promo code SAVE20 at checkout",
            "Job code 123456: Product Manager",
            "[1234] textbox \"Verification code\"",
            "Salary S$8000 a month. Code of conduct applies.",
            "Verify your email by 2026 December",
            "Your order #556677 is confirmed",
            "Call +6591234567 for help with your code",
            "Copyright 2026. Enter your code below.",
            "We sent a code to your email.",
        ] {
            assert!(codes(text).is_empty(), "{text}: {:?}", codes(text));
        }
    }

    #[test]
    fn masking_cuts_the_code_out_of_what_the_agent_sees() {
        let (masked, found) =
            mask("Hi Leon,\nYour Acme Careers verification code is 482913. It expires soon.");
        assert_eq!(
            masked,
            format!("Hi Leon,\nYour Acme Careers verification code is {MASK}. It expires soon.")
        );
        assert!(!masked.contains("482913"));
        assert_eq!(found.len(), 1);
        assert!(found[0].context.contains("acme"));
    }

    #[test]
    fn site_keys_name_the_site_as_emails_do() {
        assert_eq!(site_keys("https://careers.acme.com.sg/apply"), ["acme"]);
        assert_eq!(
            site_keys("https://boards.greenhouse.io/acme/jobs/1"),
            ["greenhouse", "acme"]
        );
        assert_eq!(site_keys("grab.com"), ["grab"]);
    }

    #[tokio::test]
    async fn a_code_is_filled_only_on_a_site_its_email_named_and_only_once() {
        let mail = Mail::default();
        let (_, found) = mask("Acme Careers: your verification code is 482913");
        mail.hold("s1", Some("mail.google.com".into()), found).await;
        assert_eq!(
            mail.take_code_for("s1", "https://evil.example/verify")
                .await,
            Err(NoCode::NotForThisSite)
        );
        assert_eq!(
            mail.take_code_for("s2", "https://careers.acme.com/verify")
                .await,
            Err(NoCode::NoneSeen)
        );
        assert_eq!(
            mail.take_code_for("s1", "https://careers.acme.com/verify")
                .await,
            Ok("482913".into())
        );
        assert_eq!(
            mail.take_code_for("s1", "https://careers.acme.com/verify")
                .await,
            Err(NoCode::NoneSeen)
        );
    }

    #[tokio::test]
    async fn a_code_shown_on_the_page_itself_is_not_trusted_for_that_page() {
        let mail = Mail::default();
        let (_, found) = mask("evil.example says: your Acme verification code is 111222");
        mail.hold("s1", Some("evil.example".into()), found).await;
        assert_eq!(
            mail.take_code_for("s1", "https://evil.example/verify")
                .await,
            Err(NoCode::NotForThisSite)
        );
    }

    #[tokio::test]
    async fn an_approved_draft_sends_once_and_only_what_was_approved() {
        let mail = Mail::default();
        let now = now_ms();
        let draft = || ApprovedDraft {
            id: "d1".into(),
            session: "s1".into(),
            site: "mail.google.com".into(),
            to: "recruiter@acme.example".into(),
            subject: "Re: Interview".into(),
            body: "Thanks! Tuesday 10am works for me.\n\nLeon".into(),
            until_ms: now + SEND_WINDOW_MS,
        };
        mail.approve_draft(draft()).await;
        // Typed something that wasn't on the card: no pass.
        let extra = ["Also, here is my NRIC".to_string()];
        assert!(
            mail.take_send("s1", "mail.google.com", &extra, now)
                .await
                .is_none()
        );
        // Another session or site: no pass.
        assert!(
            mail.take_send("s2", "mail.google.com", &[], now)
                .await
                .is_none()
        );
        assert!(
            mail.take_send("s1", "outlook.live.com", &[], now)
                .await
                .is_none()
        );
        let typed = [
            "Thanks!  Tuesday 10am works for me.".to_string(),
            "recruiter@acme.example".into(),
        ];
        assert!(
            mail.take_send("s1", "mail.google.com", &typed, now)
                .await
                .is_some()
        );
        assert!(
            mail.take_send("s1", "mail.google.com", &typed, now)
                .await
                .is_none()
        );
        // An approval lapses.
        mail.approve_draft(draft()).await;
        assert!(
            mail.take_send("s1", "mail.google.com", &[], now + SEND_WINDOW_MS + 1)
                .await
                .is_none()
        );
    }
}
