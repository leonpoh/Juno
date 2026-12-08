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
