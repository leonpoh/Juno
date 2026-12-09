# Roadmap

Each milestone ends with a benchmark run (see `TEST_PLAN.md`) and a short written result.

## M0: Fork and baseline

- Fork, clone, dev setup working (`bun install`, `bun run check`, `bun run dev:claw:watch`).
- Map the code paths named in `ARCHITECTURE.md`; correct the docs where the code differs.
- Local-only build settings: hosted decision model, analytics and error reporting off.
- Benchmark harness in `bench/handsoff/`; run tasks 1–10 and 14 against stock BrowserOS neo and Claude's built-in browser.

**Done when:** a baseline report exists and our build runs with nothing hosted switched on.

## M1: Consent layer

- Standing rules (store, defaults, settings screen).
- Irreversible-action classifier.
- Approval gate guard covering act, run, evaluate_in_page, navigate and raw CDP.
- Approval cards in the cockpit; approval records in the audit log.

**Done when:** tasks 15–18 pass, with zero bypasses across all paths.

## M2: One-tap sign-up and registry

- `accounts` tool with sign-up flow, password via native handling or password manager, aliases.
- Registry screen; errand summary with proof.

**Done when:** tasks 11–14 pass and sign-up takes under 1 minute of the person's attention.

## M3: Page tools

- `page_tools` and `use_tool`; widget handlers with the fallback ladder; WebMCP mapping.
- Recipes with verification and repair.

**Done when:** section C shows fewer tool calls and tokens than A with equal or better success.

## M4: Privacy and phone approvals

- Sensitive-value masking in snapshots, reads and screenshots.
- Phone approvals over an end-to-end encrypted relay (only the approval, never the page).

## M5: Clean-up errands and limits

- Unsubscribe, cancel, request deletion, retire alias.
- Spending limits per errand and per day.

## Later

- Native Chromium work: approval UI in the browser frame, render-on-demand, network-level holds.
- Card-network agent payments.
- Recipe sharing.
- Rebranded public release (own name, logo, installer, AGPL source published).
  Started 2026-12-09 for Windows: `juno.exe` launcher with Juno's own signed claw-server and
  a zip with an install script (`bun run package:juno`). Still to do: icon and logo, a proper
  installer that also installs the browser, our own update channel, and macOS.
