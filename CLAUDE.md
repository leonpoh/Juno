# [Product name]: a hands-off browser for everyday AI errands

This repository is a fork of BrowserOS (AGPL-3.0). We keep its agent browser and add a
**hands-off layer**: the person's AI agent (usually Claude) runs web errands on their own
computer, and the person only approves. Working codename for our code: `handsoff`.

Our specs live in `docs/handsoff/`. BrowserOS's own rules still apply: follow
`packages/browseros-agent/AGENTS.md` and `packages/browseros-agent/CLAUDE.md` for commands,
conventions and tests.

## Current phase

See `docs/handsoff/ROADMAP.md`. Until the roadmap's "Later" stage, work only in `packages/browseros-agent`
(Rust in `apps/claw-server` and `crates/`, TypeScript UI in `apps/claw-app`). Do not touch the
Chromium patches in `packages/browseros`; development runs against the installed
BrowserOS neo app.

## Where to look

- `docs/handsoff/PRODUCT.md`: who it's for, roles, what hands-off means
- `features.md`: what we need to build for the agentic layer, and what BrowserOS already gives us
- `docs/handsoff/ARCHITECTURE.md`: where our code plugs into BrowserOS
- `docs/handsoff/CONSENT.md`: standing rules, enforced approvals, audit
- `docs/handsoff/ACCOUNTS.md`: one-tap sign-up and the account registry
- `docs/handsoff/PAGE_TOOLS.md`: turning pages into typed tools, recipes, widgets
- `docs/handsoff/TEST_PLAN.md`: benchmark and baselines; the definition of done
- `docs/handsoff/WORKFLOW_TESTS.md`: whole-errand test cases (agent, browser and person together)
- `docs/handsoff/DECISIONS.md`: decisions so far and why
- `docs/handsoff/RESEARCH.md`: competitors, BrowserOS code map, sources
- `docs/handsoff/ROADMAP.md`: milestones M0–M5 and what "done" means for each
- `docs/handsoff/UPSTREAM_CHANGES.md`: every edit we make to a BrowserOS file

## Rules

- **Local only.** Sessions, logins, rules, registry, audit and replays stay on the person's computer, encrypted. No cloud sessions. Hosted BrowserOS features (the `pursue` decision model, analytics, error reporting) are off by default in our build.
- **Approvals are enforced by the browser,** never left to the agent. An action covered by a "ask first" rule or classed as irreversible is held until the person approves.
- **Secrets never reach the model.** Passwords, one-time codes and card numbers go through the password manager or BrowserOS's native password and payment handling.
- **Minimise what leaves the computer.** Mask sensitive values in snapshots and screenshots before they go to the agent.
- **Ownership is a label, not a permission** (BrowserOS's rule, kept). Restrictions come from the person's consent settings.
- **No CAPTCHA solving, no stealth.** Hand CAPTCHAs to the person; identify honestly.
- **One real person, their own accounts.** No invented identities, no throwaway phone numbers, sign-up rate limits.
- **Keep upstream mergeable.** Put our code in new modules named `handsoff_*` (Rust) or `handsoff-*` (TypeScript). Change upstream files only where a hook is needed, keep those edits small, and list each one in `docs/handsoff/UPSTREAM_CHANGES.md`.
- **Keep the AGPL licence and notices.** Don't use BrowserOS's name or logo for our product.

## How to check work

- Run BrowserOS's checks before every commit: `bun run check`, `bun run test`, and after Rust changes `bun run test:rust`, `bun run lint:rust`, `bun run fmt:rust`.
- Live browser tests: `bun run test:browser -- <command>` from `packages/browseros-agent`.
- Our benchmark lives in `bench/handsoff/`; report success, minutes of the person's attention, approvals asked, tokens and failures against the baselines.
- When you say something works, show the command and its output.
