# Allow inbox: one place for everything that needs you

## The rule

**An agent never shows you a dead end.** "Cloudflare blocked you", "403", "CAPTCHA failed" and
"login required" are not results. Each one is a moment where the agent needs a person, so it
becomes an item in the **Allow inbox**: one central queue for every check, sign-in, permission
and approval from every agent.

The agent pauses only that tab, keeps working on anything else it can, and picks up again the
moment you've done your part. Raw errors stay one level down, in the agent's timeline and the
audit log, for anyone who wants them.

This replaces the "Ask inbox" in `features.md` and the "Human help" flow BrowserOS already has
(`apps/claw-server/src/services/help.rs`). It is the same queue, with more kinds and one rule.

## What goes in the inbox

| Kind | When it appears | What you see | One-click action |
| --- | --- | --- | --- |
| **Check** | Bot check, "verify you're human", Cloudflare or Turnstile page, reCAPTCHA, hCaptcha | "Greenhouse wants to check you're human" | **Open and verify** |
| **Sign in** | Login page, expired session, two-step code, one-time code | "Sign in to Workday (Grab careers) to continue" | **Sign in** |
| **Permission** | A site asks for location, notifications, camera, downloads or pop-ups; a site isn't on the allowed list; an agent needs data outside its scope | "Let the job-hunt agent use Lever?" | **Allow** (this errand, this site, or always) |
| **Approve** | The approval gate holds an irreversible step: submit, pay, create an account, send, delete | "Submit application to Shopee?" with the values that matter | **Approve** |
| **Answer** | A new question with no saved answer ("Willing to relocate?") | The question, and where it's used | **Answer once** (saved to the answer bank) |
| **Access** | The site refuses the agent after a check: access denied, rate-limited, region-locked | "Indeed isn't letting us in right now" | **Try later**, **Use another source**, or **Open it yourself** |

Access items are the only ones with no simple "allow". They still offer a next step and never
just say "failed".

## Anatomy of an item

- **Headline** in plain words, saying what's needed, not what broke. Never "error", "failed" or "blocked" in the headline.
- **Who and why:** the agent, the errand, and what is waiting ("3 applications are waiting on this").
- **Live thumbnail** of the page, so you know what you're walking into.
- **One main button**, plus Later and Skip this site.
- **Remember** where it makes sense (permissions, allowed sites): this errand, this site, or always. A remembered choice goes into the permission ledger, where it can be revoked.
- **Age and urgency:** how long it has been waiting, and when it will expire (for example, a one-time code).

## How a check works (the Cloudflare case)

1. The agent's page lands on a check. BrowserOS already detects this (`neo-captcha`, `detect::cloudflare_wall`).
2. The browser, not the agent, opens a **Check** item and holds the agent on that tab. The agent gets `{ status: "awaiting_person", request_id }` and waits in bounded chunks, as with human help today.
3. You click **Open and verify**. The live tab comes to the front in a take-over panel with a bar: "Juno is paused here. Do the check, then it carries on."
4. The browser watches for the check to clear on the same site. When it does, it hands the tab back by itself: no "Done" button needed.
5. The agent resumes from the same step, and the item disappears from the inbox.

Things we do **not** do: solve checks automatically, send them to paid solving services,
disguise the browser, or retry in a tight loop. The paid solver backends in upstream
`neo-captcha` (`providers.rs`, `twocaptcha.rs`) stay switched off in this build. If a site keeps
checking, the agent slows down, keeps to the pacing caps, and prefers the employer's own
careers page.

## Making it fast to clear

- **Grouped:** by kind and by site. "4 sign-ins: Workday ×2, Greenhouse, Gmail". One sign-in clears every agent waiting on that site.
- **Batch actions** for approvals and permissions of the same kind ("Approve all 5"). Checks and sign-ins are done one by one, because a person has to do them.
- **Next item:** after one is done, the next one opens, so clearing the inbox is a single run.
- **Keyboard:** a global shortcut opens the inbox; Enter does the main action; J and K move.

## Where it lives

- **Top of mission control,** with a count badge. The errand cards show "Needs you (2)" and link straight to their items.
- **Glance wall:** a paused agent's thumbnail has a "Needs you" ribbon; clicking it opens the item.
- **Notifications** follow the interruption budget: anything blocking an errand notifies once; the rest goes in a digest.
- **Phone (M4):** approvals, permissions and answers work from the phone. Checks and sign-ins need the live page, so the phone shows "Needs your computer" with what it's for.

## Status words (the 5-second rule)

Every agent is in exactly one of these, with one line of plain words:

| Status | Meaning |
| --- | --- |
| Working | Doing a step; the line says which |
| Needs you | Waiting on an Allow item; the line says what for |
| Parked | Nothing answered after the wait limit; nothing lost, it resumes when you act |
| Done | Finished, with proof |
| Stopped | You stopped it, or it hit a budget; the line says which and how to continue |

There is no "Failed" status in the main view. A step that really can't be done (a "never"
rule, a site that forbids automation) shows as Stopped with a reason and a next step. The
technical error is in agent detail.

## Agent side

- Agents don't word errors for people. They report a structured blocker (`kind`, `site`, `what_is_waiting`), and the browser turns it into an item.
- If the agent misses a check, the browser catches it anyway: navigation results, HTTP 403 and 429, and known check pages are classified before the agent sees them.
- While waiting, an agent may go on with other work that doesn't depend on that tab (for example, the next shortlisted job).
- A wait never turns into a failed errand. After the wait limit, the errand is Parked.

## Changes to the code we forked

| Change | Where |
| --- | --- |
| Widen `HelpRequestKind` from `login, captcha, approval, other` to `check, sign_in, permission, approve, answer, access, other` | `contracts/claw-api/schemas/sessions.yaml`, `services/help.rs` |
| Add `site`, `errandId`, `waitingCount`, `rememberOptions`, `expiresAt` to `HelpRequest` | same |
| Browser-opened items: classify check pages, login walls, 403/429 and permission prompts before results reach the agent | `api/mcp/guards/`, `neo-captcha/src/detect` |
| Auto hand-back when a check clears or a sign-in lands | `services/help.rs`, `page_hold/` |
| Allow inbox screen, grouping, batch actions, shortcut | `apps/claw-app/screens/`, `modules/attention/` |
| Paid captcha solver backends off by default | `neo-captcha/src/config.rs`, build settings |
| Approval-gate holds (M1) open Approve items in the same queue | consent layer, see `CONSENT.md` |

## Tests that must pass

- An agent that lands on a Cloudflare check opens one Check item; no message containing "blocked", "failed" or "error" reaches the inbox, the errand card or a notification.
- Clearing the check hands the tab back by itself, and the agent resumes from the same step.
- Two agents blocked on the same site's sign-in produce one grouped item; one sign-in resumes both.
- A remembered permission appears on the ledger and is honoured until revoked.
- No item is answered by software: no solver service is called, with or without a configured key.
- An unanswered item parks the errand; it never marks it failed.
- Each agent's status and its reason can be read in under 5 seconds on mission control.
