/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { describe, expect, it } from 'bun:test'
import {
  ago,
  BOARD_COLUMNS,
  batchLabel,
  budgetLeft,
  byLane,
  columnJobs,
  errandProgress,
  formatTokens,
  isCalmHeadline,
  jobsNeedingYou,
  laneOf,
  money,
  scopeLabel,
  signupsLeftToday,
  sortAccounts,
  sortRules,
} from './handsoff.helpers'
import type {
  Account,
  AllowItem,
  ErrandCard,
  PipelineJob,
  Rule,
} from './handsoff.types'

function card(partial: Partial<ErrandCard>): ErrandCard {
  return {
    id: 'e1',
    goal: 'Apply to jobs',
    createdMs: 0,
    updatedMs: 0,
    agents: [],
    budget: { maxActions: 100, maxMinutes: 60, maxAsksPerDay: 20 },
    actionsUsed: 0,
    paused: false,
    proof: [],
    status: 'working',
    statusLabel: 'Working',
    line: '',
    needsYou: 0,
    minutesUsed: 0,
    ...partial,
  }
}

describe('handsoff helpers', () => {
  it('says how long ago in plain words', () => {
    expect(ago(1000, 10_000)).toBe('just now')
    expect(ago(0, 5 * 60_000)).toBe('5 min ago')
    expect(ago(0, 3 * 3_600_000)).toBe('3 h ago')
  })

  it('adds up progress across sub-agents', () => {
    const progress = errandProgress(
      card({
        agents: [
          {
            session: 'a',
            agent: 'A',
            goal: '',
            step: '',
            progress: { done: 1, total: 3 },
            sites: [],
            updatedMs: 0,
            timeline: [],
          },
          {
            session: 'b',
            agent: 'B',
            goal: '',
            step: '',
            progress: { done: 2, total: 2 },
            sites: [],
            updatedMs: 0,
            timeline: [],
          },
        ],
      }),
    )
    expect(progress).toEqual({ done: 3, total: 5 })
    expect(errandProgress(card({}))).toBeNull()
  })

  it('reports the tighter budget', () => {
    expect(budgetLeft(card({ actionsUsed: 50, minutesUsed: 45 }))).toBeCloseTo(
      0.25,
    )
  })

  it('labels scopes, batches and orders rules', () => {
    expect(scopeLabel({ type: 'all' })).toBe('Everyone, everywhere')
    expect(scopeLabel({ type: 'agent', agent: 'Claude' })).toBe('Agent Claude')
    expect(scopeLabel({ type: 'site', site: 'lever.co' })).toBe('lever.co')
    expect(batchLabel('approve', 5)).toBe('Approve all 5')
    const rule = (
      id: string,
      effect: Rule['effect'],
      source: Rule['source'],
    ): Rule => ({
      id,
      effect,
      source,
      scope: { type: 'all' },
      action: 'submit',
      label: id,
      createdMs: 0,
    })
    expect(
      sortRules([
        rule('d', 'ask', 'default'),
        rule('n', 'never', 'person'),
        rule('p', 'allow', 'person'),
      ]).map((r) => r.id),
    ).toEqual(['n', 'p', 'd'])
  })

  it('keeps headlines calm', () => {
    expect(isCalmHeadline("Greenhouse wants to check you're human")).toBe(true)
    expect(isCalmHeadline('Blocked by Cloudflare')).toBe(false)
  })
})

function account(partial: Partial<Account>): Account {
  return {
    id: 'a',
    site: 'greenhouse.io',
    login: 'me+greenhouse@gmail.com',
    method: 'email',
    createdMs: 0,
    createdBy: 'Claude',
    why: 'Apply',
    shared: [],
    status: 'active',
    history: [],
    ...partial,
  }
}

describe('accounts', () => {
  it('lists live accounts before closed ones, newest first', () => {
    const sorted = sortAccounts([
      account({ id: 'closed', status: 'closed', createdMs: 9 }),
      account({ id: 'old', createdMs: 1 }),
      account({ id: 'new', createdMs: 5 }),
    ])
    expect(sorted.map((a) => a.id)).toEqual(['new', 'old', 'closed'])
  })

  it('counts sign-ups left today, ignoring unfinished ones', () => {
    const now = 100 * 60 * 60 * 1000
    const accounts = [
      account({ createdMs: now - 1000 }),
      account({ createdMs: now - 2000, status: 'abandoned' }),
      account({ createdMs: now - 25 * 60 * 60 * 1000 }),
    ]
    expect(signupsLeftToday(accounts, 10, now)).toBe(9)
    expect(signupsLeftToday(accounts, 1, now)).toBe(0)
  })
})

describe('job board', () => {
  const job = (partial: Partial<PipelineJob>): PipelineJob => ({
    key: 'k',
    company: 'Acme',
    title: 'PM',
    location: '',
    url: '',
    site: '',
    source: '',
    description: '',
    fit: 50,
    reasons: [],
    concerns: [],
    flags: [],
    aggregator: false,
    stage: 'proposed',
    agent: 'Claude',
    createdMs: 0,
    updatedMs: 0,
    history: [],
    ...partial,
  })

  it('puts each stage in one column, best fit first', () => {
    const jobs = [
      job({ key: 'a', fit: 40, stage: 'shortlisted' }),
      job({ key: 'b', fit: 90, stage: 'drafting' }),
      job({ key: 'c', stage: 'skipped' }),
    ]
    const shortlisted = BOARD_COLUMNS.find((c) => c.title === 'Shortlisted')
    expect(
      columnJobs(jobs, shortlisted?.stages ?? []).map((j) => j.key),
    ).toEqual(['b', 'a'])
    const all = BOARD_COLUMNS.flatMap((c) => columnJobs(jobs, c.stages))
    expect(all).toHaveLength(2)
  })

  it('counts only the decisions that are the person’s', () => {
    expect(
      jobsNeedingYou([
        job({ stage: 'proposed' }),
        job({ stage: 'ready_for_review' }),
        job({ stage: 'submitted' }),
      ]),
    ).toBe(2)
  })
})

describe('inbox lanes', () => {
  const item = (partial: Partial<AllowItem>): AllowItem => ({
    id: partial.id ?? 'i',
    kind: 'approve',
    lane: 'approve',
    headline: 'x',
    values: [],
    agents: ['Claude'],
    sessions: [],
    waitingCount: 1,
    rememberOptions: ['once'],
    mainAction: 'Approve',
    createdMs: 0,
    expiresMs: 1,
    state: 'pending',
    ...partial,
  })

  it('keeps an email reply out of the payment lane', () => {
    const lanes = byLane([
      item({ id: 'pay', kind: 'approve', lane: 'approve' }),
      item({ id: 'reply', kind: 'update', lane: 'updates' }),
      item({ id: 'check', kind: 'check', lane: 'do' }),
    ])
    expect(lanes.approve.map((i) => i.id)).toEqual(['pay'])
    expect(lanes.updates.map((i) => i.id)).toEqual(['reply'])
    expect(lanes.do.map((i) => i.id)).toEqual(['check'])
  })

  it('works out a lane for items from an older server and puts Later last', () => {
    const old = {
      ...item({ kind: 'sign_in' }),
      lane: undefined,
    } as unknown as AllowItem
    expect(laneOf(old)).toBe('do')
    const lanes = byLane([
      item({ id: 'later', state: 'later', createdMs: 1 }),
      item({ id: 'now', createdMs: 5 }),
    ])
    expect(lanes.approve.map((i) => i.id)).toEqual(['now', 'later'])
  })

  it('formats tokens and money for people', () => {
    expect(formatTokens(900)).toBe('900')
    expect(formatTokens(640_000)).toBe('640k')
    expect(formatTokens(1_200_000)).toBe('1.2M')
    expect(money(4290, 'SGD')).toContain('42.90')
  })
})

describe('takeover bar for Juno items', () => {
  it('shows a pending Do item on its own tab, worded as what is needed', async () => {
    const { junoContextFor } = await import('./handsoff-takeover')
    const items = [
      {
        id: 'allow-1',
        kind: 'check',
        lane: 'do',
        headline: "Acme wants to check you're human",
        values: [],
        agents: ['Claude'],
        sessions: ['s1'],
        waitingCount: 1,
        browserTabId: 7,
        target: { css: '#human-check', hint: 'Tick the box' },
        rememberOptions: [],
        mainAction: 'Open and verify',
        createdMs: 5,
        expiresMs: 10,
        state: 'pending',
      },
    ] as AllowItem[]
    const context = junoContextFor(items, 7)
    expect(context?.sessionId).toBe('juno:allow-1')
    expect(context?.resumeHint).toBe('Tick the box')
    expect(junoContextFor(items, 8)).toBeNull()
  })
})
