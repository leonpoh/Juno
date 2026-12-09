import { describe, expect, it } from 'bun:test'
import type { SessionSummary } from '@browseros/claw-api'
import {
  agentBarDetail,
  agentBarText,
  agentName,
  agentOnTab,
  inkOn,
} from './agent-bar'

const session = (
  over: Partial<SessionSummary> & { tabs: number[]; state: 'active' | 'idle' },
): SessionSummary =>
  ({
    sessionId: 's',
    slug: 'claude-code',
    label: 'Claude Code',
    name: 'Practice shop',
    live: {
      state: over.state,
      browserTabs: over.tabs.map((browserTabId) => ({
        browserTabId,
        url: 'http://127.0.0.1:8765/shop.html',
        title: 'Shop',
      })),
    },
    ...over,
  }) as unknown as SessionSummary

describe('agent top bar', () => {
  it('names every spelling of Claude as Claude', () => {
    expect(agentName('claude-code')).toBe('Claude')
    expect(agentName('Claude Code')).toBe('Claude')
    expect(agentName('codex')).toBe('Codex')
  })

  it('shows only on the tabs the agent is using, preferring one acting now', () => {
    const sessions = [
      session({ tabs: [7], state: 'idle', name: 'Session on claude-code' }),
      session({ tabs: [7, 9], state: 'active', name: 'practice-shop' }),
    ]
    expect(agentOnTab(sessions, 3)).toBeNull()
    expect(agentOnTab(sessions, 7)).toEqual({
      agent: 'Claude',
      task: 'Practice shop',
      active: true,
      key: 'claude-code',
      session: 's',
    })
    const idle = agentOnTab([sessions[0]], 7)
    expect(idle).toEqual({
      agent: 'Claude',
      task: undefined,
      active: false,
      key: 'claude-code',
      session: 's',
    })
    expect(agentBarText({ agent: 'Claude', active: true, key: 'c' })).toBe(
      'Claude is driving this tab',
    )
    expect(
      agentBarText({ agent: 'Claude', active: true, key: 'c', paused: true }),
    ).toBe('Claude is paused. You have this tab')
  })
})

describe('inkOn', () => {
  it('puts dark text on light agent colours and white on dark ones', () => {
    expect(inkOn('#F26B2A')).toBe('#1a1a1a')
    expect(inkOn('#6B7280')).toBe('#ffffff')
    expect(inkOn('#1b1838')).toBe('#ffffff')
    expect(inkOn('not a colour')).toBe('#ffffff')
  })
})

describe('agentBarDetail', () => {
  const base = { agent: 'Claude', key: 'claude', task: 'Practice shop' }
  it('shows the current step while working, else the task', () => {
    expect(
      agentBarDetail({ ...base, active: true, step: 'Filling in the address' }),
    ).toBe('· Filling in the address')
    expect(agentBarDetail({ ...base, active: false, step: 'x' })).toBe(
      '· Practice shop',
    )
    expect(agentBarDetail({ ...base, active: true, paused: true })).toBe('')
  })
})
