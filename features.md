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

## 1. Mission control: knowing what every agent is doing

The core of the product.

| Feature | What it does | Status |
| --- | --- | --- |
| Mission control home | One card per errand: goal, progress, sub-agents, needs-you count, time and token spend. Sorted by what needs you (needs me, working, done) | New |
| Allow inbox | One central queue for everything that needs you, from every agent: bot checks, sign-ins, permissions, approvals, new questions. Grouped by kind and site, one click each, agent resumes by itself. Replaces raw errors like "Cloudflare blocked you". See `docs/handsoff/ALLOW_INBOX.md` | Extends human help |
| No dead-end errors | Check pages, login walls, 403/429 and permission prompts are caught by the browser and turned into Allow items; statuses are Working, Needs you, Parked, Done or Stopped, never a bare "Failed" | New |
| Glance wall | Live thumbnails of every agent's page, colour-coded, with a one-line status; click to take over | New |
| Agent detail | Plain-words step timeline, data used, sites touched, budget left; redirect, pause or take over | Extends cockpit |
| Structured status | Sub-agents report goal, step, progress, blocker and next ask as data, not free text, so the UI can render it | New |
| Intent, not clicks | Each agent shows its current step in words ("Filling in Grab's Workday application, page 3 of 6"); raw clicks one level down | New |
| Interruption budget | No notification unless something needs you; a digest otherwise; a cap on asks per errand per day | New |
| Trust dial | Per agent and per site, from "show me every submit" to more autonomy as it proves reliable | New |
| Always interruptible | Pause, redirect or take over any agent in one click; one button stops them all | Extends cockpit |
| Budgets per errand | Time, token and action limits stop a stuck agent looping | New |
| Cross-agent dedupe | A shared ledger stops two sub-agents doing the same job (e.g. applying to one role found on two sites) | New |
| Proof one click away | Every status links to the live page, the timeline, and exactly what was typed and sent | Extends replay and audit log |

## 2. Permission ledger: one place for all permissions

| Feature | What it does | Status |
| --- | --- | --- |
| Standing rules | Allowed sites, ask-first actions, never actions; scoped to all sites, a site or an errand | New (M1) |
| Enforced approval gate | Covers act, run, evaluate_in_page, navigate and raw CDP; held actions run only after approval | New (M1) |
| Irreversible-action classifier | Tells a "Pay" or "Submit" click from a "Next" click | New (M1) |
| Approval cards | Plain words, the values that matter, what can't be undone; Approve, Decline, Take over. Shown in the Allow inbox | New (M1) |
| Ledger screen | Every grant in one list: agent or errand, site, data items, accounts, spending, expiry. Revoke in one click | New |
| Data scopes | Sensitivity per profile field: share freely, share per site, always ask, never share | New |
| Time scopes | Grants tied to an errand and expiring with it ("job hunt can read employer emails until 31 Jan") | New |
| Spending limits | Per errand and per day; above the limit, always ask | New (M5) |
| Audit log | Every request, decision, rule match and refusal, with who decided | Extends audit log (M1) |

## 3. Profile and answer bank

| Feature | What it does | Status |
| --- | --- | --- |
| Local profile | CV versions, work history, education, skills, right to work, notice period, links; local and encrypted | New |
| Answer bank | The first time a new question appears ("Willing to relocate?"), the agent asks once, saves it and reuses it | New |
| Drafted, never invented | Free-text answers are drafted for approval; agents never assert a fact not in the profile or bank | New |
| Read-back | Every filled value is read back and checked against the profile | New |

## 4. Accounts and inbox, end to end

| Feature | What it does | Status |
| --- | --- | --- |
| One-tap sign-up | Prefer Google, Apple or passkey; otherwise alias + generated password + one approval | New (M2) |
| Email aliases | One alias per site or employer through your provider | New (M2) |
| Account registry | Site, login, when and why created, what was shared, status | New (M2) |
| Scoped inbox access | Pick up verification links with consent; route recruiter emails to the right application | New |
| Self-updating tracker | Applied, assessment, interview, rejected, ghosted, updated from email; follow-ups and calendar holds offered as asks | New |
| Clean-up errands | Unsubscribe, cancel, request deletion, retire alias | New (M5) |
| Guardrails | One real person; no fake identities or throwaway numbers; CAPTCHAs and one-time codes go to your Allow inbox; sign-up caps per errand, visible on the ledger | New |

## 5. Job applications: fewer, better

| Feature | What it does | Status |
| --- | --- | --- |
| Fit scoring and shortlist | The agent proposes a shortlist with reasons; you approve the list | New |
| Job pipeline board | Shortlisted, drafting, ready for review, submitted, interview, closed | New |
| Application review card | Job description on the left, tailored CV and answers on the right; profile facts marked, new text highlighted; one tap approves | New |
| Tailored CV and cover note | Drafted from your real experience per role | New |
| Pacing and caps | Sensible per-day limits; prefer employers' own careers pages over aggregators | New |
| Submitted copy | Exact answers and files of every application kept locally as proof | New |
| Scam check | Flags fake postings before any sensitive field is shared | New |
| ATS recipes | Verified recipes for Workday, Greenhouse, Lever, Ashby, iCIMS, SmartRecruiters, SuccessFactors | New (M3) |

## 6. Page tools and reliability

| Feature | What it does | Status |
| --- | --- | --- |
| Page tools | Forms become typed tools (`page_tools`, `use_tool`); WebMCP mapped when present | New (M3) |
| Widget handlers | Dropdowns, search-as-you-type, date pickers, uploads, linked fields, with a fallback ladder | New (M3) |
| Site recipes | Saved per site, verified against the live page, repaired or discarded; never skip approvals | New (M3) |
| Sensitive-value masking | Personal data masked in snapshots, reads and screenshots before the model sees them | New (M4) |
| Phone approvals | Approvals over an end-to-end encrypted relay (only the approval, never the page) | New (M4) |
| Long-running errands | Survive restarts and resume where they left off, independent of any one MCP session | New |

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

1. Mission control, Allow inbox and application review card, on top of the cockpit. Prototype the screens first.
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
