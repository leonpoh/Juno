# Decisions

Newest first. Each entry says what and why.

## 2026-12-08
- **One Inbox, four lanes; one structure for the app** (structure doc approved by Leon). Lanes: Approve (pay, submit, send as you, sign up, more tokens), Do (checks, sign-ins, codes), Answer, Updates (replies, receipts; never on the badge). An email reply is an Update; an agent replying to it is a separate Approve, so a reply can never be mistaken for a payment. The sidebar holds Home, Inbox and Activity, then a Manage group (Agents, Connections, Permissions, Spending, Profile & answers, Accounts); errands such as a job search open from Home, never from the sidebar.
- **Scopes: everyone, agent, site, errand**, narrowest wins, Never wins everywhere. A sub-agent reports `parent/child` and is covered by its parent's agent rules; pausing or removing an agent stops its sub-agents.
- **Submits and payments are approved one at a time.** Their cards offer only "Just this once", and the server ignores any wider choice sent for them; widening is done deliberately in Permissions. Payment approvals lapse after 15 minutes.
- **Tokens are a budget like money.** Agents report token use in `juno_status`; each top-level agent gets 2M tokens a day by default, a sub-agent never more than its parent. Past it, page work stops and one Approve item per agent per day asks for more. Subscription use is listed, not limited.
- **Show, don't tell: items point at the exact control.** Items carry the control's role, name and node (or a selector for an embedded check). "Show me" brings the tab forward and rings it with a spotlight drawn in BrowserOS's isolated world; it never presses anything. Juno's Do items also show on BrowserOS's in-tab takeover bar, with Hand back.
- **Embedded checks are found by element** (visible reCAPTCHA, hCaptcha, Turnstile boxes; invisible ones skipped) and cleared when their response field fills in, i.e. when the person passed them. Still never solved by software.

- **Agents pay only with the person's OK, and never see the card.** Cards live in the browser's own card store. `juno_pay request` checks the total is shown on the live page and within the limits (defaults S$100 a payment, S$200 a day, S$300 an errand), then opens one card in the Allow inbox ("Pay S$42.90 to lazada.sg?"). On approval Juno fills the saved card itself and the gate lets that session press the shop's pay button once, within 15 minutes. A guard on BrowserOS's `payment_cards` tool stops agents adding cards or typing card numbers, and allows a saved-card fill only inside an approved payment. The payment ledger is sealed with the profile key. No card saved yet becomes a "Add a card" item, not an error.
- **Two decisions per application, both the person's:** the shortlist (which roles) and the review card (what is sent). An approved review card lets the gate pass that job's Submit for that agent session for an hour, so the person isn't asked a third time. Answers the agent claims come from the profile are checked against it; anything not found is shown as written-for-this-role. Pacing defaults: 10 applications a day, 2 open with one employer. The pipeline holds CVs and answers, so it is sealed with the profile's key. Scam checks are plain, explainable flags (asks for money, chat apps, bank or ID details up front, easy money, free-mail recruiter, very short posting).
- **Page tools are rebuilt from the live page on every call** (`juno_page_tools`, `juno_use_tool`). A DOM-only script in BrowserOS's isolated world reads the forms and fills them with widget handlers (native setter and events, option matching for selects, radios and type-ahead, date normalising), reading every value back. Fields that don't stick are reported for `act`, which uses real input. Submitting is never part of a page tool, so every submit still meets the gate. Secret fields are never read or filled. Recipes store only labels, locators and profile hints per site, are checked against the live page each time, repaired by label, or discarded.
- **State lives in small JSON files under `<browserclaw_dir>/handsoff/`** (rules, errands, ledger, accounts, consent audit as JSON lines), written atomically, not in BrowserOS's SQLite schema, so upstream migrations never collide with ours. The profile is the exception: one AES-256-GCM sealed file with a 0600 key file beside it.
- **Agents talk to Juno through `juno_*` MCP tools** (`juno_status`, `juno_ask`, `juno_claim`, `juno_done`, `juno_profile`, `juno_accounts`), listed only on local installs. They change no page, so page-changing steps still go through the gate.
- **One approval per sign-up.** `juno_accounts plan` checks the caps (default 10 a day, 1 per site), picks the login (Gmail plus-address, own domain, iCloud Hide My Email made by the person, or Sign in with Google/Apple) and shows one sign-up card. Approving it lets the gate pass that site's "Create account" button for that agent session for 30 minutes, so the person isn't asked twice. Passwords are generated by Juno and saved straight into the browser's password store; the agent only gets the credential id.
- **No dead-end errors; one central Allow inbox.** Bot checks, sign-ins, permissions, approvals and new questions from every agent go into one queue instead of surfacing as failures like "Cloudflare blocked you". The person does their part in one click and the agent resumes by itself. Checks are handed to the person, never solved by software; upstream's paid solver backends stay off. Spec: `ALLOW_INBOX.md`.

## 2026-12-07

- **Fork BrowserOS and add our hands-off layer.** BrowserOS already provides an agent browser (snapshot, act with settled diffs, run scripts, human help, native password and payment handling, per-agent tab groups, replay). What it lacks is trust and hand-off: rules the person sets, approvals the browser enforces, accounts, pages turned into tools. Forking saves months.
- **We accept AGPL-3.0.** Our fork stays open source. That also helps trust: people can check what a browser holding their logins does.
- **Local only.** Everything runs and is stored on the person's computer. Hosted BrowserOS features (the `pursue` decision model, analytics, error reporting) are off by default.
- **Drop the custom agent-first engine.** On one computer with a few errands, drawing pixels is cheap and compatibility matters most. Chromium (via BrowserOS) stays. Render-on-demand may return later as a Chromium patch.
- **Approvals are enforced by the browser,** not requested by the agent. BrowserOS leaves this to the agent; it is our main addition.
- **Keep BrowserOS's rule that tab ownership is a label, not a permission.** They tried locks and removed them: the person's tabs became unreachable, and a lost MCP session orphaned an agent's own tabs. Restrictions come from consent settings the person can see and change.
- **Agent identity must not depend on an MCP session.** The 2026-07-28 MCP revision removed protocol-level sessions.
- **First errand: one-tap sign-up with an account registry.** Repetitive, painful, measurable, and close to identity and payments.
- **Secrets through password managers** (BrowserOS native handling, 1Password, Bitwarden). The model never sees passwords, one-time codes or card numbers.
- **Main metric: minutes of the person's attention per errand,** alongside success rate.

## 2026-12-06 (earlier direction, superseded where it conflicts)

- Target everyday Claude users; person = manager, Claude = team lead, helpers = workers.
- No CAPTCHA solving, no stealth; identify honestly.
- Approve plans, not clicks; standing rules.
- The agent interface is the product; the browser underneath can change.
