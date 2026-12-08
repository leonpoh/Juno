# Decisions

Newest first. Each entry says what and why.

## 2026-12-08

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
