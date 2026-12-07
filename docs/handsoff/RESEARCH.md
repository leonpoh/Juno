# Research notes (checked 7 Dec 2026)

## BrowserOS neo, our base

- Open-source "second browser for your agents", Chromium fork (based on ungoogled-chromium, Chromium 155), AGPL-3.0. Repo: https://github.com/browseros-ai/BrowserOS
- Agent code: `packages/browseros-agent` (Bun + TypeScript apps and packages; Rust crates and `apps/claw-server`). Chromium build: `packages/browseros` (about 100 GB to build).
- MCP tools: snapshot, act, run, navigate, tabs, read, grep, screenshot, pdf, download, upload, evaluate_in_page, request and await human help, credentials, payment cards, name session, pursue (hosted, billed).
- Guards that refuse actions: `captcha_busy`, `person_control`, `navigate_scheme`, `browser_connected` (`apps/claw-server/src/api/mcp/dispatch.rs`).
- Safety pieces: untrusted page content wrapped with per-call markers (`trust_boundary.rs`); secrets redacted (`sensitive.rs`); flows mark the one irreversible step with `commit: true`.
- Services worth reusing: `help.rs` (pending human-help requests), `page_hold/` (working overlay, take over), `audit.rs`, `cockpit/`, `replay/`, `recordings/`.
- Hosted pieces to switch off: `decisions.rs` (has `for_build(hosted)`), `ultrafast_meter.rs`, `error_reporting/`, analytics.

### Why BrowserOS made its choices (from code comments and docs)

- **Ownership is a label, not a lock.** Locks made the person's own tabs unreachable, and the MCP 2026-07-28 revision removed protocol sessions, which orphaned agents' pages. Their comment: restrictions should be a consent decision the user can see and change. Nobody has built that yet; that is our layer.
- **Built for watching:** the cockpit and replay assume the person is looking. Hands-off needs rules and approvals instead.
- **Hosted decision model** to fund the project; we keep everything local.

## Neighbours

| Product | What it is | Relevance |
| --- | --- | --- |
| Claude's built-in browser | Chromium-based browser pane in the Claude desktop app, launched 26 Aug 2026; separate from the person's Chrome; sign-ins persist across sessions | Baseline to beat; no standing rules, registry or page tools |
| Claude in Chrome | Extension acting in the person's own Chrome | Baseline; shares the person's everyday browser |
| 1Password for Claude (Jul 2026) | Lets Claude sign in from the vault without secrets reaching the model | Integrate rather than rebuild |
| 1Password for Agents (22 Oct 2026) | Agents sign in without seeing credentials; the person approves which credential, for which task, for how long | Integrate; shows the market wants "agents act, people approve" |
| Cloudflare Kitesurf | Agent-first engine (Blitz, Stylo, Boa) on Workers, announced 7 Aug 2026 | Cloud only; not for personal sessions |
| WebMCP (Chrome) | Sites annotate forms as typed tools; origin trial from Chrome 149 | Use first when present (`PAGE_TOOLS.md`) |
| Stagehand, AgentQL, Skyvern | Developer tools for intent-level actions and form filling | Ideas for page tools and recipes |
| ego lite, Vercel agent-browser | Compact snapshots with element refs | Same idea BrowserOS already implements |
| Blitz, Lightpanda, Servo, Ladybird | Alternative engines | Dropped for now; Chromium compatibility wins on one computer |

## Bot checks and identity

- Modern defences score trust (fingerprint, cookies, TLS, behaviour) rather than asking "are you human?".
- Amazon's revised terms (reported Aug 2026) require agents to identify themselves and forbid circumventing challenges.
- Direction: Web Bot Auth and signed agents. We identify honestly and hand CAPTCHAs to the person.

## Token costs

- Images cost ⌈width/28⌉ × ⌈height/28⌉ visual tokens (up to 1,568 on the standard tier, 4,784 on high resolution).
- Pilot (6 Dec): structure-first used about half the tokens of screenshots for the same 5 tasks.

## Sources

- BrowserOS: https://github.com/browseros-ai/BrowserOS
- Claude built-in browser: https://claude.com/blog/cowork-built-in-browser and https://support.claude.com/en/articles/16607400-use-the-built-in-browser-in-claude-cowork
- 1Password for Claude: https://1password.com/it/press/2026/july/1password-for-claude
- 1Password for Agents: https://1password.com/press/2026/october/1password-for-agents-trust-layer-personal-ai-agents and https://1password.com/blog/1password-for-ai-agents
- Kitesurf launch: https://techcrunch.com/2026/08/07/cloudflare-launches-kitesurf-a-browser-built-for-ai-agents/
- WebMCP declarative API: https://developer.chrome.com/docs/ai/webmcp/declarative-api
- Stagehand act(): https://www.mintlify.com/browserbase/stagehand/methods/act
- AgentQL: https://docs.agentql.com/intro/why-agentql
- Skyvern: https://www.skyvern.com/
- Vercel agent-browser: https://github.com/vercel-labs/agent-browser
- Blitz: https://github.com/DioxusLabs/blitz
- Lightpanda: https://github.com/lightpanda-io/browser
- Web Bot Auth and signed agents: https://workos.com/blog/web-bot-auth-identify-ai-agents
- Amazon agent terms: https://ppc.land/captcha/
- Claude vision costs: https://platform.claude.com/docs/en/build-with-claude/vision
