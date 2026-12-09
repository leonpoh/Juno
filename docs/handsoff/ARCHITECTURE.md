# Architecture

```
Claude (Claude app or Claude Code)
   │  MCP (BrowserOS neo's endpoint, loopback only)
   ▼
claw-server (Rust, on the person's computer)
   ├─ BrowserOS MCP tools: snapshot, act, run, navigate, tabs, read, grep, credentials …
   ├─ BrowserOS guards: person_control, captcha_busy, navigate_scheme, browser_connected
   ├─ OUR handsoff_consent: rules + enforced approval gate (a new guard + hold)
   ├─ OUR handsoff_accounts: sign-up flow, registry, aliases
   ├─ OUR handsoff_pagetools: forms → typed tools, recipes
   ├─ OUR handsoff_privacy: masking in snapshots and screenshots
   └─ OUR handsoff_report: errand summaries with proof
   │  CDP
   ▼
BrowserOS neo (Chromium fork, installed app)  ──►  websites
   ▲
claw-app (TypeScript UI in the new-tab cockpit)
   ├─ BrowserOS screens: cockpit, audit, replay, settings, task detail
   └─ OUR screens: approval cards, standing rules, account registry, errand summaries
```

## Where each module plugs in

Verify paths against the current code before starting; these are from commit `86d302c`.

### `handsoff_consent` (rules and enforced approvals)

- **Guard:** add a guard beside `apps/claw-server/src/api/mcp/guards/` (`person_control`, `captcha_busy`). It inspects every page-changing dispatch (act, run steps, navigate, evaluate_in_page). When a rule says "ask first" or the classifier marks the step irreversible, it does not refuse; it **holds** the action and opens an approval request.
- **Pending requests:** reuse the pattern in `services/help.rs` (in-memory registry, bounded waits, cockpit hand-back) for approval requests, so agents wait the same way they wait for human help.
- **Classifier:** decide irreversibility from the target element (button text, form action, payment fields), the request about to be sent (method, URL, payment endpoints), and BrowserOS's flow `commit` marker where present.
- **`run` scripts:** gate inside the script bridge too (`script_hook.rs`), or the gate is bypassable.
- **Raw CDP and `evaluate_in_page`:** treat page-changing calls as gated; never let a script path skip a rule.
- **Storage:** rules and approval records in the claw-server database (`src/db/`), approvals added to the audit log.

BrowserOS's comment in `effects/page_ownership_notice.rs` says restrictions belong in "a consent decision belonging to the user, expressed somewhere the user can see and change". That is this module.

### `handsoff_accounts`

- New MCP tool `accounts` (actions: `signup`, `list`, `unsubscribe`, `close`), see `ACCOUNTS.md`.
- Passwords generated and saved through BrowserOS's native password handling (`credentials`) or the person's password manager; the tool returns only "saved".
- Registry in the local database; screen in `claw-app`.

### `handsoff_pagetools`

- New MCP tool `page_tools` that returns a page's forms and lists as typed tools and tables, and `use_tool` that executes one by driving the real elements through BrowserOS's input layer, then reads values back. See `PAGE_TOOLS.md`.
- Built on BrowserOS's snapshot (`crates/browseros-core/src/snapshot/`).

### `handsoff_privacy`

- Masking pass in the snapshot and read formatters (`crates/browseros-mcp/src/format/`) and on screenshots: card numbers, ID numbers, one-time codes, and values the person marks private.

### `handsoff_report`

- At errand end, build a summary: what was done, approvals given, confirmations (emails, confirmation numbers), links to replay. Shown in the cockpit; returned to the agent in short form.

## How Juno starts (`crates/handsoff_launcher`)

The person opens `juno.exe`, not neo. The launcher:

1. Holds `%LOCALAPPDATA%\Juno\juno.lock`; a second launch only opens a window.
2. Verifies `server/browseros-claw-server-rs.exe` against its `.sig` with Juno's Ed25519
   release key (compiled in by `bun run package:juno`); refuses to start otherwise.
3. Starts neo's `chrome.exe` with `--disable-browseros-server --disable-browseros-extensions
   --load-extension=<install>/ui`, a free CDP port, `--browseros-server-port=9230`, and
   Juno's own profile (`%LOCALAPPDATA%\Juno\Profile`).
4. When CDP answers, writes `server.json` (the sidecar, `devMode: false`) and starts Juno's
   server with hosted switches stripped from its environment and
   `BROWSERCLAW_DIR=%LOCALAPPDATA%\Juno\State`; re-verifies and restarts it if it stops.
5. Stops the server when the browser closes.

Neo's bundled server, and any over-the-air replacement BrowserOS ships for it, never runs
under Juno. Logs: `%LOCALAPPDATA%\Juno\logs`.

## Local-only build settings

- Hosted decision model (`services/decisions.rs`, `pursue`, ultrafast) disabled.
- Analytics and error reporting off by default.
- MCP endpoint loopback only (BrowserOS default).
- Database and recordings encrypted at rest (check what BrowserOS does today; add if missing).

## Later: Chromium-level work

Only when a need can't be met in claw-server: native approval UI in the browser frame,
render-on-demand, network-level holds. These go in `packages/browseros/chromium_patches`
and need the full Chromium build (about 100 GB of disk).
