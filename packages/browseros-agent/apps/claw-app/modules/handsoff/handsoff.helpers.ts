/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Pure helpers for Juno's screens: wording, colours and ordering, kept apart from React so they
 * are easy to test. The rule they serve: any agent's status can be read in under five seconds.
 */

import type {
  Account,
  AccountRequest,
  AccountStatus,
  AllowItem,
  ErrandCard,
  ErrandStatus,
  ItemKind,
  JobStage,
  Lane,
  PipelineJob,
  Remember,
  Rule,
  Scope,
} from './handsoff.types'

/** Status colour classes. One colour per status word, everywhere. */
export const STATUS_TONE: Record<ErrandStatus, string> = {
  needs_you:
    'bg-amber-500/15 text-amber-700 dark:text-amber-300 ring-amber-500/40',
  working: 'bg-sky-500/15 text-sky-700 dark:text-sky-300 ring-sky-500/40',
  parked: 'bg-zinc-500/15 text-zinc-700 dark:text-zinc-300 ring-zinc-500/40',
  stopped: 'bg-rose-500/15 text-rose-700 dark:text-rose-300 ring-rose-500/40',
  done: 'bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 ring-emerald-500/40',
}

export const KIND_LABEL: Record<ItemKind, string> = {
  approve: 'Approvals',
  check: 'Checks',
  sign_in: 'Sign-ins',
  permission: 'Permissions',
  answer: 'Questions',
  access: 'Sites to open yourself',
  other: 'Other',
  update: 'Updates',
}

/** Lanes in the order the person sees them, with what each one is for. */
export const LANES: { lane: Lane; label: string; lede: string }[] = [
  {
    lane: 'approve',
    label: 'Approve',
    lede: 'Say yes or no to something an agent wants to do as you.',
  },
  {
    lane: 'do',
    label: 'Do',
    lede: 'Only your hands can do these, in the page. Show me points at the exact spot.',
  },
  {
    lane: 'answer',
    label: 'Answer',
    lede: 'Questions about you, answered once and saved.',
  },
  {
    lane: 'updates',
    label: 'Updates',
    lede: 'Worth knowing; nothing to do.',
  },
]

/** The lane an item belongs to; older servers don't send one. */
export function laneOf(item: AllowItem): Lane {
  if (item.lane) return item.lane
  switch (item.kind) {
    case 'approve':
    case 'permission':
      return 'approve'
    case 'answer':
      return 'answer'
    case 'update':
      return 'updates'
    default:
      return 'do'
  }
}

/** Items by lane, in lane order, oldest first, "Later" last within a lane. */
export function byLane(items: AllowItem[]): Record<Lane, AllowItem[]> {
  const out: Record<Lane, AllowItem[]> = {
    approve: [],
    do: [],
    answer: [],
    updates: [],
  }
  for (const item of items) out[laneOf(item)].push(item)
  for (const lane of Object.values(out)) {
    lane.sort(
      (a, b) =>
        Number(a.state === 'later') - Number(b.state === 'later') ||
        a.createdMs - b.createdMs,
    )
  }
  return out
}

export const REMEMBER_LABEL: Record<Remember, string> = {
  once: 'Just this once',
  errand: 'For this errand',
  site: 'Always on this site',
  agent: 'Always for this agent',
  always: 'Always',
}

/** "1.2M", "640k", "900". */
export function formatTokens(count: number): string {
  if (count >= 1_000_000)
    return `${(count / 1_000_000).toFixed(count >= 10_000_000 ? 0 : 1)}M`
  if (count >= 1_000) return `${Math.round(count / 1_000)}k`
  return String(count)
}

/** "S$42.90" from minor units. */
export function money(minor: number, currency: string): string {
  try {
    return new Intl.NumberFormat(undefined, {
      style: 'currency',
      currency,
    }).format(minor / 100)
  } catch {
    return `${currency} ${(minor / 100).toFixed(2)}`
  }
}

/** "3 min ago", "just now", "2 h ago". */
export function ago(ms: number, now = Date.now()): string {
  const seconds = Math.max(0, Math.round((now - ms) / 1000))
  if (seconds < 45) return 'just now'
  const minutes = Math.round(seconds / 60)
  if (minutes < 60) return `${minutes} min ago`
  const hours = Math.round(minutes / 60)
  if (hours < 48) return `${hours} h ago`
  return `${Math.round(hours / 24)} days ago`
}

/** "4 of 10" or nothing, for an errand's overall progress across its agents. */
export function errandProgress(
  card: ErrandCard,
): { done: number; total: number } | null {
  let done = 0
  let total = 0
  for (const agent of card.agents) {
    if (agent.progress && agent.progress.total > 0) {
      done += agent.progress.done
      total += agent.progress.total
    }
  }
  return total > 0 ? { done, total } : null
}

/** Budget left as a share of the tighter of the two limits, 0 to 1. */
export function budgetLeft(card: ErrandCard): number {
  const actions = 1 - card.actionsUsed / Math.max(1, card.budget.maxActions)
  const minutes = 1 - card.minutesUsed / Math.max(1, card.budget.maxMinutes)
  return Math.max(0, Math.min(1, Math.min(actions, minutes)))
}

/** The main button's words for an item, with the batch form for a group. */
export function mainActionLabel(item: AllowItem): string {
  return item.mainAction || 'Open'
}

export function batchLabel(kind: ItemKind, count: number): string {
  if (kind === 'approve') return `Approve all ${count}`
  if (kind === 'permission') return `Allow all ${count}`
  return `Do all ${count}`
}

/** Plain words for where a rule applies. */
export function scopeLabel(scope: Scope): string {
  switch (scope.type) {
    case 'all':
      return 'Everyone, everywhere'
    case 'agent':
      return `Agent ${scope.agent}`
    case 'site':
      return scope.site
    case 'errand':
      return `Errand ${scope.errand.slice(-6)}`
  }
}

export const EFFECT_LABEL: Record<Rule['effect'], string> = {
  allow: 'Allowed',
  ask: 'Ask me first',
  never: 'Never',
}

/** Rules ordered as the ledger shows them: never, then the person's, then remembered, then defaults. */
export function sortRules(rules: Rule[]): Rule[] {
  const rank = (rule: Rule) =>
    rule.effect === 'never'
      ? 0
      : rule.source === 'person'
        ? 1
        : rule.source === 'remembered'
          ? 2
          : 3
  return [...rules].sort(
    (a, b) => rank(a) - rank(b) || b.createdMs - a.createdMs,
  )
}

/** Words that must never reach a headline the person sees (ALLOW_INBOX.md). */
export function isCalmHeadline(text: string): boolean {
  return !/\b(error|failed|blocked)\b/i.test(text)
}

export const ACCOUNT_STATUS_LABEL: Record<AccountStatus, string> = {
  creating: 'Being created',
  active: 'Active',
  unsubscribed: 'Unsubscribed',
  closure_requested: 'Closure requested',
  closed: 'Closed',
  abandoned: 'Not finished',
}

export const ACCOUNT_REQUEST_LABEL: Record<AccountRequest, string> = {
  unsubscribe: 'Unsubscribe from emails',
  cancel_subscription: 'Cancel subscription',
  delete_account: 'Request deletion',
  retire_alias: 'Retire alias',
}

/** Accounts that still exist first (newest first), then closed and unfinished ones. */
export function sortAccounts(accounts: Account[]): Account[] {
  const gone = (account: Account) =>
    account.status === 'closed' || account.status === 'abandoned' ? 1 : 0
  return [...accounts].sort(
    (a, b) => gone(a) - gone(b) || b.createdMs - a.createdMs,
  )
}

/** How many sign-ups are left today under the person's daily cap. */
export function signupsLeftToday(
  accounts: Account[],
  perDay: number,
  now = Date.now(),
): number {
  const day = 24 * 60 * 60 * 1000
  const today = accounts.filter(
    (account) =>
      account.status !== 'abandoned' && now - account.createdMs < day,
  ).length
  return Math.max(0, perDay - today)
}

/** The pipeline board's columns, left to right. Skipped jobs are hidden behind a toggle. */
export const BOARD_COLUMNS: { title: string; stages: JobStage[] }[] = [
  { title: 'Waiting for your OK', stages: ['proposed'] },
  { title: 'Shortlisted', stages: ['shortlisted', 'drafting'] },
  { title: 'Ready for your review', stages: ['ready_for_review'] },
  { title: 'Submitted', stages: ['approved', 'submitted'] },
  { title: 'Interview', stages: ['interview'] },
  { title: 'Closed', stages: ['closed'] },
]

export const JOB_STAGE_LABEL: Record<JobStage, string> = {
  proposed: 'Waiting for your OK',
  shortlisted: 'Shortlisted',
  skipped: 'Skipped',
  drafting: 'Being drafted',
  ready_for_review: 'Ready for your review',
  approved: 'Approved, sending',
  submitted: 'Submitted',
  interview: 'Interview',
  closed: 'Closed',
}

/** Jobs in a board column, best fit first. */
export function columnJobs(
  jobs: PipelineJob[],
  stages: JobStage[],
): PipelineJob[] {
  return jobs
    .filter((job) => stages.includes(job.stage))
    .sort((a, b) => b.fit - a.fit || b.updatedMs - a.updatedMs)
}

/** How many decisions on the board are the person's to make. */
export function jobsNeedingYou(jobs: PipelineJob[]): number {
  return jobs.filter(
    (job) => job.stage === 'proposed' || job.stage === 'ready_for_review',
  ).length
}

export function fitTone(fit: number): string {
  if (fit >= 75)
    return 'bg-emerald-100 text-emerald-900 dark:bg-emerald-900/40 dark:text-emerald-100'
  if (fit >= 50)
    return 'bg-amber-100 text-amber-900 dark:bg-amber-900/40 dark:text-amber-100'
  return 'bg-muted text-muted-foreground'
}
