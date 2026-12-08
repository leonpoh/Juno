/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { describe, expect, it } from 'bun:test'
import {
  ago,
  batchLabel,
  budgetLeft,
  errandProgress,
  isCalmHeadline,
  scopeLabel,
  signupsLeftToday,
  sortAccounts,
  sortRules,
} from './handsoff.helpers'
import type { Account, ErrandCard, Rule } from './handsoff.types'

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
    expect(scopeLabel({ type: 'all' })).toBe('All sites')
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
