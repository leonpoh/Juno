# Features: what we need to build the agentic layer

This is the build list for the agentic layer we add on top of
[BrowserOS](https://github.com/browseros-ai/BrowserOS) (AGPL-3.0). BrowserOS already gives us the
browser, page actions and a basic agent cockpit (listed at the end). On top of that we build one
place to manage all your AI agents: see what each one is doing, control what each one is
allowed to do, and hand off long errands without watching. First use case: applying for jobs.

"New" means we build it; "Extends" means we build on an existing BrowserOS piece.

Forked from upstream commit `86d302c` (3 Dec 2026). BrowserOS ships almost daily, so check the
paths below against the current code before building.

## Principles

1. **The interface is the product.** A person can only run as many agents as they can
   understand at a glance. Any agent's status should be clear in under 5 seconds.
2. **The browser decides when to ask, not the agent.** Rules are enforced; agents can't bypass them.
3. **No dead ends.** A bot check, login wall or permission prompt is never shown as an error.
   It becomes an item in one central Allow inbox; you do your part and the agent carries on.
4. **People approve plans and irreversible steps, not clicks.**
5. **Agents never invent facts about you.** Everything comes from your profile and answer bank.
6. **Secrets never reach the model.** The password manager fills them.
7. **Fewer, better applications.** Quality over volume; no mass-apply.
8. **Local and private by default.** Everything runs on your computer.
9. **Show, don't tell.** When the person is needed, the browser and the agent show them in the
   page what to do (the exact button spotlit, a pointer, a short guide), instead of writing
   instructions. Every feature below says how it shows you.

## 1. Mission control: knowing what every agent is doing

The core of the product.

| Feature | What it does | How it shows you | Status |
| --- | --- | --- | --- |
| Mission control home | One card per errand: goal, progress, sub-agents, needs-you count, time and token spend. Sorted by what needs you (needs me, working, done) | Each card shows a live thumbnail of the agent's page with the step it's on, not just a status word | New |
| Allow inbox | One central queue for everything that needs you, from every agent: bot checks, sign-ins, permissions, approvals, new questions. Grouped by kind and site, one click each, agent resumes by itself. Replaces raw errors like "Cloudflare blocked you". See `docs/handsoff/ALLOW_INBOX.md` | Each item opens the held tab at the exact button, field or check, spotlit, with the guide panel ready | Extends human help |
| No dead-end errors | Check pages, login walls, 403/429 and permission prompts are caught by the browser and turned into Allow items; statuses are Working, Needs you, Parked, Done or Stopped, never a bare "Failed" | The item opens the blocked page with the check spotlit; the agent carries on once it's cleared | New |
| Glance wall | Live thumbnails of every agent's page, colour-coded, with a one-line status; click to take over | Thumbnails mark where the agent is about to click; hover shows the pointer | New |
| Agent detail | Plain-words step timeline, data used, sites touched, budget left; redirect, pause or take over | Timeline lines are linked to the page: hover lights up the element each step touched | Extends cockpit |
| Structured status | Sub-agents report goal, step, progress, blocker and next ask as data, not free text, so the UI can render it | The blocker is shown as a spotlit element on the page, not described in text | New |
| Intent, not clicks | Each agent shows its current step in words ("Filling in Grab's Workday application, page 3 of 6"); raw clicks one level down | The step words sit beside a pointer on the page, so words and action match | New |
| Interruption budget | No notification unless something needs you; a digest otherwise; a cap on asks per errand per day | Batched asks open as one guided walk-through, step by step | New |
| Trust dial | Per agent and per site, from "show me every submit" to more autonomy as it proves reliable | Before raising trust, shows the last few runs as replays so the person sees what they're trusting | New |
| Always interruptible | Pause, redirect or take over any agent in one click; one button stops them all | Clicking or typing in an agent tab pauses it and shows Hand back in the page | Extends cockpit |
| Budgets per errand | Time, token and action limits stop a stuck agent looping | When a budget runs out, shows where the agent stopped and what it would do next | New |
| Cross-agent dedupe | A shared ledger stops two sub-agents doing the same job (e.g. applying to one role found on two sites) | Shows both matching jobs side by side with the one being kept marked | New |
| Proof one click away | Every status links to the live page, the timeline, and exactly what was typed and sent | Show me: replays the agent's steps on the page, each click marked where it landed | Extends replay and audit log |

## 2. Permission ledger: one place for all permissions

| Feature | What it does | How it shows you | Status |
| --- | --- | --- | --- |
| Standing rules | Allowed sites, ask-first actions, never actions; scoped to all sites, a site or an errand | A new rule is shown on the page it affects: "On this site, I'll always ask before this button" | New (M1) |
| Enforced approval gate | Covers act, run, evaluate_in_page, navigate and raw CDP; held actions run only after approval | A held action shows the exact element, spotlit, with what pressing it will do | New (M1) |
| Irreversible-action classifier | Tells a "Pay" or "Submit" click from a "Next" click | Irreversible buttons get a visible marker in the page while the agent works | New (M1) |
| Approval cards | Plain words, the values that matter, what can't be undone; Approve, Decline, Take over. Shown in the Allow inbox | Open into the page: the filled form or checkout, the button to be pressed spotlit | New (M1) |
| Ledger screen | Every grant in one list: agent or errand, site, data items, accounts, spending, expiry. Revoke in one click | Each grant links to a replay of when it was used | New |
| Data scopes | Sensitivity per profile field: share freely, share per site, always ask, never share | Shows which fields on a page a value would go into before it's shared | New |
| Time scopes | Grants tied to an errand and expiring with it ("job hunt can read employer emails until 31 Jan") | Shows the errand timeline with the grant's end date on it | New |
| Spending limits | Per errand and per day; above the limit, always ask | Payment approvals show the checkout with the total and saved card highlighted, and what's left of the limit | New (M5) |
| Audit log | Every request, decision, rule match and refusal, with who decided | Every entry links to the page moment it happened (replay) | Extends audit log (M1) |

## 3. Profile and answer bank

| Feature | What it does | How it shows you | Status |
| --- | --- | --- | --- |
| Local profile | CV versions, work history, education, skills, right to work, notice period, links; local and encrypted | Shows which page fields each profile value filled | New |
| Answer bank | The first time a new question appears ("Willing to relocate?"), the agent asks once, saves it and reuses it | New questions are asked in place: the field is spotlit with the question beside it | New |
| Drafted, never invented | Free-text answers are drafted for approval; agents never assert a fact not in the profile or bank | Each filled field is tagged in the page with its source: profile, saved answer or new draft | New |
| Read-back | Every filled value is read back and checked against the profile | Mismatches are spotlit on the page with the expected value beside them | New |

## 4. Accounts and inbox, end to end

| Feature | What it does | How it shows you | Status |
| --- | --- | --- | --- |
| One-tap sign-up | Prefer Google, Apple or passkey; otherwise alias + generated password + one approval | The pointer walks to the Google, Apple or passkey button; the guide waits on each screen | New (M2) |
| Email aliases | One alias per site or employer through your provider | Shows the alias in the email field before the form is sent | New (M2) |
| Account registry | Site, login, when and why created, what was shared, status | Each account links to a replay of how it was made | New (M2) |
| Scoped inbox access | Pick up verification links with consent; route recruiter emails to the right application | Shows the email and the link it will open before using it | New |
| Self-updating tracker | Applied, assessment, interview, rejected, ghosted, updated from email; follow-ups and calendar holds offered as asks | Each status change links to the email that caused it | New |
| Clean-up errands | Unsubscribe, cancel, request deletion, retire alias | Walks the person to the site's own cancel or delete button when the site needs a human | New (M5) |
| Guardrails | One real person; no fake identities or throwaway numbers; CAPTCHAs and one-time codes go to your Allow inbox; sign-up caps per errand, visible on the ledger | A CAPTCHA or code opens the tab at that box, spotlit, with one line: "Do this; I'll carry on after" | New |

## 5. Job applications: fewer, better

| Feature | What it does | How it shows you | Status |
| --- | --- | --- | --- |
| Fit scoring and shortlist | The agent proposes a shortlist with reasons; you approve the list | Reasons point to the lines of the job post they come from, highlighted | New |
| Job pipeline board | Shortlisted, drafting, ready for review, submitted, interview, closed | Each card opens the application page as the agent left it | New |
| Application review card | Job description on the left, tailored CV and answers on the right; profile facts marked, new text highlighted; one tap approves | Guided review: steps through only the new answers in the real form, then lands on Submit | New |
| Tailored CV and cover note | Drafted from your real experience per role | Shows what changed against the base CV, line by line | New |
| Pacing and caps | Sensible per-day limits; prefer employers' own careers pages over aggregators | Shows the day's plan, which roles today and which wait | New |
| Submitted copy | Exact answers and files of every application kept locally as proof | Shows the form exactly as submitted, not a text summary | New |
| Scam check | Flags fake postings before any sensitive field is shared | Highlights the parts of the posting that look wrong | New |
| ATS recipes | Verified recipes for Workday, Greenhouse, Lever, Ashby, iCIMS, SmartRecruiters, SuccessFactors | Recipes replay as a visible walk-through the person can watch once before trusting | New (M3) |

## 6. Page tools and reliability

| Feature | What it does | How it shows you | Status |
| --- | --- | --- | --- |
| Page tools | Forms become typed tools (`page_tools`, `use_tool`); WebMCP mapped when present | Shows the form fields the tool will fill, outlined on the page | New (M3) |
| Widget handlers | Dropdowns, search-as-you-type, date pickers, uploads, linked fields, with a fallback ladder | When a widget fails, the guide shows the person the one control to set by hand | New (M3) |
| Site recipes | Saved per site, verified against the live page, repaired or discarded; never skip approvals | A repaired recipe shows the changed step on the page before it's saved | New (M3) |
| Sensitive-value masking | Personal data masked in snapshots, reads and screenshots before the model sees them | Shows the person which parts were masked, blurred in the preview the model got | New (M4) |
| Phone approvals | Approvals over an end-to-end encrypted relay (only the approval, never the page) | Shows a picture of the spotlit button with the approval; Approve presses it | New (M4) |
| Long-running errands | Survive restarts and resume where they left off, independent of any one MCP session | On resume, shows where it picked up: the tab at the step it left off | New |

## 7. Show, don't tell: browser and agent in sync

Shared by every feature above. Design: [how a person manages agents in the browser](https://claude.ai/artifact/F1ViQskxa2UiHocbU71dtn).

| Feature | What it does | How it shows you | Status |
| --- | --- | --- | --- |
| Deep-linked asks | Every Do, Approve and Answer item is tied to a tab and the exact element on it | Tapping the item opens that tab, scrolls to the element and spotlights it | New |
| Held tab | While an item waits, the agent can't scroll, reload or navigate that tab | The tab shows "Waiting for you" and the element stays where the item says | Extends `page_hold/` |
| Done detection | Juno notices when the person has done the step (check passed, signed in, button clicked) | The item clears itself and the agent resumes; no "I'm done" button | Extends `help.rs` |
| Guide panel | A small panel docked beside the tab: "Step 1 of 2", one sentence, Back and Skip | Never covers the element it points at | New |
| Pointer | A visible pointer moves to the element before the agent asks or acts | For allowed steps, shows where the agent is about to click so the person can stop it | New |
| Show me | Replays the agent's recent steps on the page | Each click marked where it landed | Extends replay |
| Linked log | Each activity line is tied to the element it touched | Hover a line to light up that spot in the page | Extends cockpit |
| Take over and hand back | Clicking or typing in an agent tab pauses the agent at once | The tab shows Hand back; the agent carries on from the person's edits | Extends `page_hold/` |
| Learn once | After the person does a step by hand, offer "Let the agent do this next time" where rules allow | Saves a rule; never offered for human checks or payments | New |
| No dead ends | Errors never end in text like "blocked by the site" | The page as it stands, the blocking element spotlit, and what happens once it's cleared | New |

## 8. What agents need next (agreed 8 Dec 2026)

In build order. Every row keeps the rules above: approvals enforced by the browser, secrets never reach the model, show, don't tell.

| Feature | What it does | How it shows you | Status |
| --- | --- | --- | --- |
| Protection from page instructions | Text from pages, emails and files is marked untrusted before it reaches the agent; instruction-like text ("ignore your rules", "send your CV to…") is flagged; a step that doesn't fit the errand (new site, new recipient, data the errand never needed) is held as an Approve item | The item quotes the page text that asked for it and spotlights where it sits on the page | New |
| Email and codes | Reads sign-up confirmations and one-time codes and passes them to the browser, never to the model; tracks replies to applications; drafts replies the person approves | Replies land in Updates; a draft reply is an Approve item showing the exact email; a code fill shows "Code filled from your inbox" | New |
| Files | Attaches the person's CV and documents, keeps what agents download, makes a tailored CV or cover letter per role | Before an upload: a preview of exactly which file goes to which site; downloads listed on the errand | New |
| Watching and scheduling | Errands that run on a schedule or wait for a change ("new PM roles", "price below S$40") | The watch shows on Home with its next run; only a change reaches the Inbox | New |
| Memory and resume | An errand picks up after a restart or a new chat; per-site knowledge (forms, quirks) carries to the next visit | The errand page shows "Resumed from step 4"; the site card shows what Juno already knows | Extends recipes |
| Calendar | Offers interview slots from the person's free time and books them on approval | Approve item with the slots on a mini calendar | New |
| Proof and undo | Every submission, payment and sign-up keeps its confirmation, a screenshot and its cancel, return or withdraw deadline | One-click "Withdraw", "Cancel" or "Unsubscribe" on the record, done by an agent after approval | New |
| Separate profiles | Each agent or errand can run in its own browser profile, with its own cookies and logins | The tab mark names the profile; a research agent can't reach your signed-in bank tab | Extends BrowserOS profiles |
| Phone approvals | Approve, Decline and Later from a phone notification | Same card as the Inbox, money and submits still once at a time | New |
| Why it did that | Each step in Activity carries the agent's reason and the element it touched | Hover a step to light up the element; the reason in one line | Extends linked log |

## Already in BrowserOS (reuse, don't rebuild)

| Capability | Where |
| --- | --- |
| Accessibility-tree snapshot with `[ref=eN]` handles | `crates/browseros-mcp/src/tools/snapshot.rs`, `format/` |
| Actions: click, type, fill (batched), select, check, scroll, drag, dialogs | `tools/act.rs`, `crates/browseros-core/src/input/` |
| Settled diff after actions | `settle.rs`, `format/diff.rs` |
| `run`: sandboxed scripts composing snapshot, act and verify | `tools/run.rs` |
| `read` (Markdown), `grep`, screenshots, PDF, downloads, uploads | `tools/` |
| Human help: login, one-time code, CAPTCHA, approvals; take over and hand back (becomes the Allow inbox) | `apps/claw-server/src/services/help.rs`, `page_hold/` |
| Native passwords and payment cards; sensitive calls redacted | `tools/credentials.rs`, `tools/payment_cards.rs`, `tools/sensitive.rs` |
| Untrusted page content wrapped in per-call markers | `crates/browseros-mcp/src/trust_boundary.rs` |
| Per-agent tab groups, cockpit dashboard, replay, audit log | `services/cockpit/`, `db/audit_log.rs`, `apps/claw-app/screens/` |
| Guards that refuse actions | `apps/claw-server/src/api/mcp/guards/` |
| Token estimates per tool result | `crates/browseros-mcp/src/token_estimate.rs` |
| One-click MCP connection for Claude Code and Claude Desktop | `services/claude_desktop.rs` |

## Turned off in this build

- `pursue` / ultrafast (hosted decision model)
- Paid CAPTCHA solver backends in `neo-captcha` (checks go to the person instead)
- Usage analytics and error reporting (opt-in only)

## First slice (jobs MVP)

1. Mission control, Allow inbox and application review card, on top of the cockpit, with deep-linked asks and the guide panel (section 7). Prototype the screens first.
2. Profile and answer bank, local and encrypted.
3. Consent layer (M1) plus data and time scopes.
4. Recipes for Greenhouse, Lever and Workday, with sign-up, alias and registry (M2).
5. Shortlist approval and submitted-copy proof.
6. Inbox-driven tracker as the follow-on.

**Success measure:** 10 tailored applications on 3 different ATSs with under 10 minutes of
your attention in total, zero invented answers, zero secrets sent to the model, and zero
duplicates.

## Non-goals

- Mass auto-apply, or automating sites whose terms forbid it (e.g. LinkedIn Easy Apply)
- CAPTCHA solving, stealth fingerprinting, fake identities
- Cloud sessions
- Being your everyday reading browser
