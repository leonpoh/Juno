/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { describe, expect, test } from 'bun:test'
import type { SessionSummary } from '@browseros/claw-api'
import {
  canShowMakeSkill,
  isDraftable,
  newestDraftableId,
} from './skill-draft.helpers'

const NOW = Date.parse('2026-11-18T12:00:00Z')

function task(overrides: Partial<SessionSummary> = {}): SessionSummary {
  return {
    sessionId: 's1',
    slug: 'claude-code',
    label: 'Claude Code',
    name: 'Browsed www.flipkart.com',
    startedAt: NOW,
    durationMs: 300_000,
    dispatchCount: 6,
    toolSequence: [],
    status: 'done',
    errorCount: 0,
    ...overrides,
  }
}

describe('who sees the button', () => {
  test('the button shows for a draftable task or one with a skill', () => {
    expect(canShowMakeSkill(task())).toBe(true)
    expect(canShowMakeSkill(task({ skillName: 'neo-x' }))).toBe(true)
    expect(canShowMakeSkill(task({ status: 'failed' }))).toBe(false)
  })

  test('only finished or cleanly stopped tasks with steps and no skill', () => {
    expect(isDraftable(task())).toBe(true)
    expect(isDraftable(task({ status: 'cancelled', errorCount: 0 }))).toBe(true)
    expect(isDraftable(task({ status: 'cancelled', errorCount: 2 }))).toBe(
      false,
    )
    expect(isDraftable(task({ status: 'failed' }))).toBe(false)
    expect(isDraftable(task({ dispatchCount: 1 }))).toBe(false)
    expect(isDraftable(task({ skillName: 'neo-x' }))).toBe(false)
  })

  test('the newest draftable task is the one always shown', () => {
    const tasks = [
      task({ sessionId: 'live', status: 'live' }),
      task({ sessionId: 'saved', skillName: 'neo-x' }),
      task({ sessionId: 'first' }),
      task({ sessionId: 'second' }),
    ]
    expect(newestDraftableId(tasks)).toBe('first')
  })
})
