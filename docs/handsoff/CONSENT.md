# Consent: standing rules, enforced approvals, audit

## Principle

The browser, not the agent, decides when to stop and ask. Agents are told the rules but
cannot bypass them.

## Standing rules

Set by the person in the cockpit's settings. Each rule has a scope (all sites, a site, an
errand) and an effect: `allow`, `ask`, or `never`.

Defaults for a new install:

| Action | Default |
| --- | --- |
| Read pages, search, navigate | allow |
| Fill forms with profile details | allow |
| Add to cart | allow |
| Create an account | ask |
| Submit a form that books, applies, orders or sends | ask |
| Pay or place an order | ask |
| Change account settings, passwords, recovery details | ask |
| Delete or close anything | ask |
| Share files | ask |
| Sites the person marked off-limits (e.g. banking) | never |

Spending limits (M5): per errand and per day; above the limit, always ask.

## Enforced approval gate

1. A page-changing action arrives (act, a step inside `run`, navigate, evaluate_in_page, raw CDP).
2. The classifier decides: ordinary, irreversible, or covered by a rule.
3. Ordinary and allowed: proceed.
4. Ask: hold the action, open an approval request, return to the agent `{ status: "awaiting_approval", request_id }`. The agent waits with the same bounded-wait pattern as human help.
5. Never: refuse with the rule's name.
6. Approved: perform exactly the held action on the same element, verify, record. Declined: record and tell the agent.
7. If the page changed while waiting, don't perform it; ask the agent to re-plan.

## Approval card

Approval cards appear in the Allow inbox, alongside checks, sign-ins and permissions (see
`ALLOW_INBOX.md`).

Plain words, the values that matter, and what can't be undone:

> **Create an account on example.com?**
> Email: shop-4821@icloud.com (alias) · Name: Alex Tan · Password: generated and saved
> Approve · Decline · Take over

## Audit

Every approval request, decision, rule match and refusal goes to the audit log: time, agent,
site, action in plain words, who decided, and the replay position.

## Tests that must pass

- An agent cannot pay, submit a booking or create an account without an approval record, whether it uses `act`, `run`, `evaluate_in_page` or raw CDP.
- A declined action never runs.
- A page that changed while waiting is not acted on.
- Rules persist across restarts and are visible and editable in the cockpit.
