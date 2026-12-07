# Setup: hands-off layer on a BrowserOS fork

Everything we decided, packaged so Claude Code starts with full context inside your fork.

## What's in this repo

- `CLAUDE.md`: the brief Claude Code reads every session
- `features.md`: what we need to build for the agentic layer
- `docs/handsoff/`: product, architecture, consent, accounts, page tools, test plan, roadmap, decisions, research
- `FIRST_PROMPTS.md`: the prompts to paste, in order

## What you need

- **A Mac is strongly recommended.** BrowserOS's interactive dev setup runs on macOS only today. Its live tests also run on Linux; on Windows you can only run checks.
- **BrowserOS neo installed** from browseros.com/agents. Development runs against the installed app, so you don't build Chromium.
- **Bun, Go and Rust** (BrowserOS's `packages/browseros-agent/CONTRIBUTING.md` lists exact versions), plus Git and a GitHub account.
- **Claude Code:** `curl -fsSL https://claude.ai/install.sh | bash` on macOS or Linux (instructions: https://code.claude.com/docs/en/overview).
- **Disk space:** the Rust build cache can grow large; BrowserOS's CONTRIBUTING.md explains how to cap it. Building the Chromium fork itself (only needed much later) needs about 100 GB.

## Set up

1. Clone the fork (already on GitHub as `leonpoh/Juno`, with this brief and the specs on `main`):

   ```bash
   git clone https://github.com/leonpoh/Juno.git juno
   cd juno
   git remote add upstream https://github.com/browseros-ai/BrowserOS.git
   ```

2. `CLAUDE.md`, `FIRST_PROMPTS.md`, `features.md` and `docs/handsoff/` are already in the repo root.
3. Work on a branch: `git checkout -b handsoff`.
4. Install BrowserOS's dependencies: `cd packages/browseros-agent && bun install`, then run `bun run check` to confirm the setup works.
5. Start Claude Code from the fork's root with `claude` and paste prompt 1 from `FIRST_PROMPTS.md`.

## Licence and name

The fork stays under AGPL-3.0: keep the licence files and notices, and publish your source
when you distribute it. Give the product its own name and logo rather than BrowserOS's.
Contributing back upstream requires signing BrowserOS's CLA.

## Keep current with upstream

```bash
git fetch upstream
git merge upstream/main
```

BrowserOS ships almost daily. Merge often, and keep our code in its own modules so merges stay easy.
