import { describe, expect, it } from 'bun:test'
import type { SessionSummary } from '@browseros/claw-api'
import { agentBarText, agentName, agentOnTab } from './agent-bar'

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
    })
    const idle = agentOnTab([sessions[0]], 7)
    expect(idle).toEqual({ agent: 'Claude', task: undefined, active: false })
    expect(agentBarText({ agent: 'Claude', active: true })).toBe(
      'Claude is working in this tab',
    )
  })
})
