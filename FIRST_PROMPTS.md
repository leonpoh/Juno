# First prompts

Paste these into Claude Code, from the fork's root, one at a time. Run `/clear` between
milestones so each starts fresh.

## 1. Orientation (M0)

```
Read CLAUDE.md, features.md and every file in docs/handsoff/. Then read
packages/browseros-agent/AGENTS.md and CONTRIBUTING.md.

Check each code path named in docs/handsoff/ARCHITECTURE.md and features.md against the
current code. Write what differs into docs/handsoff/ARCHITECTURE.md and fix the paths.
Don't change any code yet. Finish with a short list of questions for me.
```

## 2. Dev setup and local-only build (M0)

```
Get the dev setup working: bun install, bun run check, bun run test. Then find every
hosted or reporting feature (decision model, pursue/ultrafast, analytics, error
reporting) and make our build keep them off by default, with the smallest possible edits.
Log each upstream edit in docs/handsoff/UPSTREAM_CHANGES.md. Run the checks and show
the output.
```

## 3. Benchmark harness (M0)

```
Build the benchmark in bench/handsoff/ for tasks 1–10 and 14 in docs/handsoff/TEST_PLAN.md.
It should record success, tool calls, tokens, time, and minutes of the person's attention.
Run it against stock BrowserOS neo and write the results to bench/handsoff/RESULTS.md.
Stop and tell me how to run the Claude built-in browser baseline by hand.
```

## 4. Consent layer (M1)

```
/goal Implement docs/handsoff/CONSENT.md. Plan first and show me the plan. Then build the
rules store, the irreversible-action classifier, and the approval gate guard covering act,
run, evaluate_in_page, navigate and raw CDP. Reuse the pending-request pattern in
services/help.rs. Add approval cards to the cockpit and records to the audit log. Write
tests for tasks 15–18 first. Done when those tests pass and bun run check is clean.
```

After it finishes:

```
Use a subagent to review the consent layer as an attacker: try to perform a held action
without approval through every path you can find. Fix what it finds.
```

## 5. One-tap sign-up (M2)

```
/goal Implement docs/handsoff/ACCOUNTS.md: the accounts tool, sign-up flow, password via
native handling, aliases, registry screen and errand summary. Use only practice sites.
Done when benchmark tasks 11–14 pass and no tool result contains a password.
```

## Habits

- Ask for a plan before large changes.
- Keep commits small; run the checks before each.
- When something works, ask for the command and its output.
- Merge from upstream weekly: `git fetch upstream && git merge upstream/main`.
