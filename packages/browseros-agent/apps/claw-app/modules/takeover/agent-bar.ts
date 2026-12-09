/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * The bar across the top of a tab an agent is using, so the person always knows which tabs are
 * the agent's. It reads the live sessions the takeover bar already polls; it never blocks a
 * click (only its Hide button takes the pointer), so an agent clicking near the top still hits
 * the page.
 */

import type { SessionSummary } from '@browseros/claw-api'

export interface AgentOnTab {
  /** "Claude", "Codex": how the person knows the agent. */
  agent: string
  /** The task's name, when the agent gave one. */
  task?: string
  /** Acting right now, rather than holding the tab between steps. */
  active: boolean
}

export type AgentTabPollResponse = { agent: AgentOnTab | null }

/** "claude-code", "Claude Code", "claude" -> "Claude"; "codex" -> "Codex". */
export function agentName(raw: string): string {
  const flat = raw.toLowerCase().replace(/[^a-z0-9]/g, '')
  if (flat.startsWith('claude')) return 'Claude'
  const first = raw.split('/')[0].trim()
  return first ? first.charAt(0).toUpperCase() + first.slice(1) : 'An agent'
}

/** Names the server makes up when the agent gave none ("Session on claude-code") are left out. */
function taskName(session: SessionSummary): string | undefined {
  const name = session.name?.trim()
  if (!name || /^session on /i.test(name)) return undefined
  // "practice-shop-check" reads as "Practice shop check".
  const words = /^[a-z0-9]+(-[a-z0-9]+)+$/.test(name)
    ? name.replaceAll('-', ' ')
    : name
  return words.charAt(0).toUpperCase() + words.slice(1)
}

/** The agent using this Chrome tab, from the live sessions; the most active one wins. */
export function agentOnTab(
  sessions: SessionSummary[],
  tabId: number,
): AgentOnTab | null {
  let found: AgentOnTab | null = null
  for (const session of sessions) {
    const live = session.live
    if (!live?.browserTabs.some((tab) => tab.browserTabId === tabId)) continue
    const here: AgentOnTab = {
      agent: agentName(session.label || session.slug),
      task: taskName(session),
      active: live.state === 'active',
    }
    if (!found || (here.active && !found.active)) found = here
  }
  return found
}

export const AGENT_BAR_CSS = `
:host { all: initial; }
.bar {
  position: fixed; top: 0; left: 0; right: 0; z-index: 2147483000;
  display: flex; align-items: center; justify-content: center; gap: 8px;
  height: 26px; padding: 0 12px;
  font: 500 12.5px/1 system-ui, -apple-system, "Segoe UI", sans-serif;
  color: #ffffff; background: #1b1838; box-shadow: 0 1px 4px rgba(0,0,0,.25);
  pointer-events: none;
}
.bar.idle { background: #3a3566; }
.bar[hidden] { display: none; }
.dot { width: 8px; height: 8px; border-radius: 50%; background: #b9b2ff; }
.bar:not(.idle) .dot { background: #6d5efc; box-shadow: 0 0 0 0 rgba(185,178,255,.7); animation: pulse 1.6s infinite; }
@keyframes pulse { 70% { box-shadow: 0 0 0 6px rgba(185,178,255,0); } 100% { box-shadow: 0 0 0 0 rgba(185,178,255,0); } }
@media (prefers-reduced-motion: reduce) { .bar .dot { animation: none !important; } }
.task { color: #cfcaff; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 40vw; }
.hide {
  pointer-events: auto; margin-left: 6px; border: 0; border-radius: 4px; cursor: pointer;
  padding: 3px 7px; font: inherit; color: #cfcaff; background: transparent;
}
.hide:hover { background: rgba(255,255,255,.12); color: #fff; }
`

export interface AgentBar {
  update: (agent: AgentOnTab | null) => void
  destroy: () => void
}

/** The text the bar shows, kept apart so tests can read it. */
export function agentBarText(agent: AgentOnTab): string {
  return agent.active
    ? `${agent.agent} is working in this tab`
    : `${agent.agent} is using this tab`
}

export function createAgentBar(container: HTMLElement): AgentBar {
  const bar = document.createElement('div')
  bar.className = 'bar'
  bar.hidden = true
  bar.setAttribute('role', 'status')
  const dot = document.createElement('span')
  dot.className = 'dot'
  const text = document.createElement('span')
  const task = document.createElement('span')
  task.className = 'task'
  const hide = document.createElement('button')
  hide.className = 'hide'
  hide.type = 'button'
  hide.textContent = 'Hide'
  bar.append(dot, text, task, hide)
  container.append(bar)

  // Hidden by the person: stays hidden on this page until another agent or task shows up.
  let hiddenFor: string | null = null
  let shownFor: string | null = null
  hide.addEventListener('click', () => {
    hiddenFor = shownFor
    bar.hidden = true
  })

  return {
    update(agent) {
      const id = agent ? `${agent.agent}|${agent.task ?? ''}` : null
      shownFor = id
      if (!agent || id === hiddenFor) {
        bar.hidden = true
        return
      }
      text.textContent = agentBarText(agent)
      task.textContent = agent.task ? `· ${agent.task}` : ''
      bar.classList.toggle('idle', !agent.active)
      bar.hidden = false
    },
    destroy() {
      bar.remove()
    },
  }
}
