# Accounts: one-tap sign-up and the registry

## Goal

Creating an account takes under a minute of the person's attention: one approval, plus a
one-time code or CAPTCHA only when the site demands it.

## Sign-up flow

1. **Find the sign-up page.** Prefer "Sign in with Google or Apple" or a passkey when offered (one tap or Face ID for the person).
2. **Prepare details:** an email alias for this site from the person's provider (iCloud Hide My Email, Gmail plus address, or their own domain); name, address and phone from the local profile.
3. **Password:** generated and saved through BrowserOS's native password handling or the person's password manager. The agent only sees "password saved".
4. **Approval card** (rule: "create an account" = ask by default).
5. **Fill and submit** using page tools; read every value back.
6. **Verification:** confirmation emails to the alias are opened by the browser with the person's consent; one-time codes and CAPTCHAs go to the person as a prompt; never solved or typed by the agent.
7. **Registry entry** and an errand summary.

## Account registry

| Field | Example |
| --- | --- |
| Site | example.com |
| Login | shop-4821@icloud.com (alias) |
| Created | 2026-12-08, by Claude, approved by the person |
| Why | "Order a replacement charger" |
| Shared | name, email, shipping address |
| Password | stored in password manager (reference only) |
| Status | active / unsubscribed / closure requested / closed |

Actions from the registry: unsubscribe from emails, cancel a subscription, request account
deletion, retire the alias.

## Guardrails

- One real person creating their own accounts. No invented identities.
- No throwaway or virtual phone numbers.
- Rate limit sign-ups per day (default 10) and per site (default 1 unless the person allows more).
- Identify honestly as an agent where sites support it.
- Never solve CAPTCHAs.

## Test sites

Use sites built for automation practice for development and the benchmark (for example the
sign-up flow on automationexercise.com). Never create real accounts on real services during
tests without the person's explicit go-ahead.
