# Changes to BrowserOS files

Every edit we make to an upstream file goes here, so merges from BrowserOS stay easy.
New files of our own (`handsoff_*`, `handsoff-*`) don't need listing.

| Date | File | Change | Why |
| --- | --- | --- | --- |
| 2026-12-08 | `crates/browseros-mcp/src/framework.rs` | New `InnerCallHook::gate_primitive` with a no-op default | Lets the consent gate hold or refuse each primitive inside a `run` script, raw CDP included |
| 2026-12-08 | `crates/browseros-mcp/src/tools/run.rs` | Calls `gate_primitive` before dispatching each primitive | Same; without it scripts would bypass the rules |
| 2026-12-08 | `apps/claw-server/src/api/mcp/script_hook.rs` | Implements `gate_primitive` by calling `guards::handsoff_gate::gate_primitive` | Same |
| 2026-12-08 | `apps/claw-server/src/api/mcp/dispatch.rs` | Adds `handsoff_gate::guard` (last guard) and the `handsoff-checks` effect; pipeline test updated for 5 guards | Enforced approvals; no dead ends |
| 2026-12-08 | `apps/claw-server/src/api/mcp/guards/mod.rs`, `effects/mod.rs`, `services/mod.rs` | Declare our modules | Module wiring |
| 2026-12-08 | `apps/claw-server/src/api/mcp/service.rs` | Lists and routes the `juno_*` tools (local installs only); tool-surface tests include them | Agent-facing status, Allow inbox, ledger, profile |
| 2026-12-08 | `apps/claw-server/src/app.rs` | `AppState.handsoff` | Shared state for the gate, inbox and screens |
| 2026-12-08 | `apps/claw-server/src/api/http/mod.rs` | `/api/v1/handsoff/*` routes | Cockpit API |
| 2026-12-08 | `apps/claw-server/Cargo.toml` | `ring` dependency (already in the tree via rustls) | Profile encryption |
| 2026-12-08 | `apps/claw-server/tests/routes.rs`, `tests/fixtures/free_path/*.txt` | Expected tool lists include the `juno_*` tools | Tool surface changed on purpose |
| 2026-12-08 | `apps/claw-server/src/api/mcp/service.rs` | Juno tools that touch pages (`juno_accounts`, `juno_page_tools`, `juno_use_tool`) capture the session's browser view (same admission as browser tools) and pass it to the handsoff tool call | Page tools, and saving a generated password without the agent seeing it |
| 2026-12-08 | `apps/claw-server/src/api/http/mod.rs` | `/api/v1/handsoff/accounts*` routes | Accounts screen |
| 2026-12-08 | `apps/claw-server/src/api/http/mod.rs` | `/api/v1/handsoff/jobs*` routes | Jobs board and review card |
| 2026-12-08 | `apps/claw-server/src/api/mcp/guards/handsoff_gate.rs` (ours) hooked on BrowserOS's `payment_cards` tool and its `tool:payment_cards` script primitive | Agents can't add cards or type card numbers; a saved-card fill passes only inside an approved payment | Payments |
| 2026-12-08 | `apps/claw-server/src/api/mcp/service.rs` | `juno_pay` also captures the browser view (listing saved cards, reading the page total, filling the saved card) | Payments |
| 2026-12-08 | `apps/claw-server/src/api/http/mod.rs` | `/api/v1/handsoff/wallet*` routes (cards, limits, add card; the security code is never stored) | Wallet screen |
| 2026-12-08 | `apps/claw-server/tests/routes.rs`, `tests/fixtures/free_path/*.txt` | Expected tool lists include `juno_pay` | Tool surface changed on purpose |
| 2026-12-08 | `apps/claw-server/src/api/http/mod.rs` | `/api/v1/handsoff/allow/{id}/show` and `/api/v1/handsoff/agents*` routes | Show me; Agents page |
| 2026-12-08 | `apps/claw-server/tests/fixtures/free_path/*.txt` | `juno_status` schema gains `tokens` | Token budgets |
| 2026-12-08 | `apps/claw-app/entrypoints/newtab/App.tsx` | Juno routes: Home, Inbox (old `/allow` redirects), errand page, Agents, Spending | App redesign |
| 2026-12-08 | `apps/claw-app/components/layout/AppSidebar.tsx`, `app-sidebar.data.ts`, `app-sidebar.data.test.ts` | Juno brand and icon; Home, Inbox, Activity plus a Manage group; the Inbox badge counts Juno's items | App redesign; BrowserOS's name and logo aren't used for our product |
| 2026-12-08 | `apps/claw-app/modules/takeover/takeover-bridge.ts` | Falls back to Juno's Do item for the tab (`handsoff-takeover.ts`), and routes its Hand back to Juno | Hand back on Juno's checks and sign-ins |
| 2026-12-08 | `apps/claw-server/src/api/mcp/dispatch.rs`, `api/mcp/effects/mod.rs` | Adds the `handsoff-untrusted` effect after `handsoff-checks`, and lists it in the pipeline test | Protection from page instructions |
| 2026-12-08 | `apps/claw-server/src/api/mcp/dispatch.rs`, `api/mcp/effects/mod.rs` | Adds the `handsoff-codes` effect before `handsoff-checks`, and lists it in the pipeline test | Codes never reach the model |
| 2026-12-08 | `apps/claw-server/tests/routes.rs`, `tests/fixtures/free_path/*.txt` | Expect `juno_code` and `juno_mail` in the tool list | Email and codes |
| 2026-12-08 | `apps/claw-server/src/api/mcp/dispatch.rs`, `api/mcp/effects/mod.rs` | Adds the `handsoff-files` effect (downloads to the shelf) after `handsoff-untrusted`, and lists it in the pipeline test | Files |
| 2026-12-08 | `apps/claw-server/src/api/http/mod.rs` | `/api/v1/handsoff/files` and `/api/v1/handsoff/files/{id}` routes | Files |
| 2026-12-08 | `apps/claw-server/tests/routes.rs`, `tests/fixtures/free_path/*.txt` | Expect `juno_files` in the tool list | Files |
| 2026-12-08 | `apps/claw-server/src/api/http/mod.rs` | `/api/v1/handsoff/*` restricted to Juno's app origin (like the plan routes); `/settings/changes` and `/settings/{id}/undo` routes | Agents can't approve or change settings through a web page |
| 2026-12-08 | `apps/claw-server/tests/routes.rs`, `tests/fixtures/free_path/*.txt` | Expect `juno_settings`; new test that web pages get 403 from Juno's API | Settings with approval |
| 2026-12-08 | `apps/claw-server/src/runtime.rs` | A `juno watches` background task, ticking every minute | Watching |
| 2026-12-08 | `apps/claw-server/src/api/http/mod.rs` | `handsoff_watch` module; `/api/v1/handsoff/watches` and `/watches/{id}` routes | Watching |
| 2026-12-08 | `apps/claw-server/tests/routes.rs`, `tests/fixtures/free_path/*.txt` | Expect `juno_watch` | Watching |
| 2026-12-08 | `apps/claw-server/src/api/http/mod.rs` | `/api/v1/handsoff/memory` and `/memory/{id}` routes | Memory |
| 2026-12-08 | `apps/claw-server/tests/routes.rs`, `tests/fixtures/free_path/*.txt` | Expect `juno_memory` and `juno_resume` | Memory and resume |
| 2026-12-08 | `apps/claw-server/src/api/http/mod.rs` | `/api/v1/handsoff/calendar`, `/calendar/{id}` and `/calendar/{id}/ics` routes | Calendar |
| 2026-12-08 | `apps/claw-server/tests/routes.rs`, `tests/fixtures/free_path/*.txt` | Expect `juno_calendar` | Calendar |
| 2026-12-08 | `apps/claw-server/src/api/mcp/dispatch.rs`, `api/mcp/effects/mod.rs` | `handsoff-proof` effect after `handsoff-files` | Proof and undo |
| 2026-12-08 | `apps/claw-server/src/api/http/mod.rs` | `/api/v1/handsoff/proofs`, `/proofs/{id}/screenshot`, `/proofs/{id}/undo` routes | Proof and undo |
| 2026-12-08 | `apps/claw-server/tests/routes.rs`, `tests/fixtures/free_path/*.txt` | Expect `juno_proof` | Proof and undo |
| 2026-12-08 | `apps/claw-app/screens/audit/Audit.tsx` | Juno's proof list above the task history | Proof and undo |
| 2026-12-08 | `apps/claw-server/src/app.rs` | `withheld_features`: profile choice isn't withheld once the person gives an agent or errand its own profile | Separate profiles |
| 2026-12-08 | `apps/claw-server/src/api/mcp/service.rs` | Both tool-list watchers also notify when Juno's profile assignments start or stop | Separate profiles |
| 2026-12-08 | `apps/claw-server/src/api/http/mod.rs` | `/api/v1/handsoff/browser-profiles` route | Separate profiles |
| 2026-12-08 | `apps/claw-server/src/api/http/mod.rs` | `/api/v1/handsoff/steps` and `/steps/{id}/show` routes | Why in Activity |
| 2026-12-08 | `apps/claw-app/screens/audit/Audit.tsx` | Juno's step list under the proof list | Why in Activity |
| 2026-12-08 | `apps/claw-server/tests/fixtures/free_path/*.txt` | `juno_status` gains `why` | Why in Activity |
| 2026-12-09 | `apps/claw-server/src/app.rs` | No BrowserOS billing gateway, and the hosted decisions worker (pursue, skill drafts) built with no URL | No paid plans; nothing talks to BrowserOS's servers |
| 2026-12-09 | `apps/claw-server/src/services/billing/mod.rs` | Without a gateway the plan reads as every feature on (`juno_unlocked`), never for sale | Every plan-gated feature on: ultrafast flows, choosing a browser profile |
| 2026-12-09 | `apps/claw-server/tests/billing_routes.rs` | The no-gateway test expects the unlocked plan | Same |
| 2026-12-09 | `apps/claw-app/components/skills/MakeSkillButton.tsx`, `FreeMakeSkillDialog.tsx` and its test | Make it a skill always takes the agent path; the "Get ultrafast" link is gone; cloud-draft tests skipped | No upgrade prompts; no BrowserOS cloud |
| 2026-12-09 | `apps/claw-server/src/services/decisions.rs`, `tests/decisions.rs` | No worker URLs compiled in (staging, release, override) | Pursue and cloud drafts removed |
| 2026-12-09 | `apps/claw-server/src/api/mcp/service.rs`, `service/pursue.rs` | `pursue_offered` is always false; a call to `pursue` is an unknown tool | Same |
| 2026-12-09 | `apps/claw-server/src/services/harness_skills.rs`, `harness_skills/playwright.rs` | The ultrafast agent guide no longer adds the pursue section or description | Same |
| 2026-12-09 | `apps/claw-server/src/api/http/sessions.rs`, `tests/skills.rs` | POST skill-draft answers 410 `removed` | Same |
| 2026-12-09 | `apps/claw-server/tests/canonical_routes.rs` | No-gateway plan test expects `active` | Unlocked plan |
| 2026-12-09 | `apps/claw-app/components/skills/*`, `screens/skill-draft/*` | Draft sheet, hook and confirm dialog deleted; Make it a skill opens the agent dialog or the saved skill | Same |
| 2026-12-09 | `package.json` | `package:juno` script runs `scripts/build/handsoff-package.ts` | Juno launcher and signed server package |
| 2026-12-09 | `Cargo.lock` | Entry for the new `handsoff_launcher` crate (no new downloads) | Same |
