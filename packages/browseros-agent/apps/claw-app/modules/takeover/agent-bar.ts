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
  /** The roster name to pause or resume it by ("claude-code"). */
  key: string
  /** Paused by the person, from this bar or the Agents page. */
  paused?: boolean
  /** The agent's own colour, the same as its tab group ("#F26B2A" for Claude). */
  color?: string
  /** Its session, to look up what it is doing now. */
  session?: string
  /** What it is doing now, in plain words ("Filling in the address"). */
  step?: string
}

/** What the bar sends the background when a button is pressed. */
export interface AgentTabAction {
  type: 'agent-tab-action'
  key: string
  action: 'pause' | 'resume'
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
      key: session.slug || session.label,
      color: session.color,
      session: session.sessionId,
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
  color: var(--ink, #ffffff); background: var(--agent, #1b1838); box-shadow: 0 1px 4px rgba(0,0,0,.25);
  pointer-events: none;
}
.bar.idle, .bar.paused { background: var(--agent-soft, #3a3566); }
.frame {
  position: fixed; inset: 0; z-index: 2147482999; pointer-events: none;
  box-shadow: inset 0 0 0 3px var(--agent, #6d5efc);
}
.frame[hidden] { display: none; }
.bar[hidden] { display: none; }
.dot { width: 8px; height: 8px; border-radius: 50%; background: var(--ink, #b9b2ff); opacity: .85; }
.bar:not(.idle) .dot { box-shadow: 0 0 0 0 rgba(255,255,255,.7); animation: pulse 1.6s infinite; }
@keyframes pulse { 70% { box-shadow: 0 0 0 6px rgba(255,255,255,0); } 100% { box-shadow: 0 0 0 0 rgba(255,255,255,0); } }
@media (prefers-reduced-motion: reduce) { .bar .dot { animation: none !important; } }
.task { color: var(--ink, #cfcaff); opacity: .8; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 40vw; }
.act {
  pointer-events: auto; border: 1px solid var(--ink, #fff); border-radius: 4px; cursor: pointer;
  padding: 3px 8px; font: inherit; color: var(--ink, #fff); background: transparent;
}
.act:hover { background: rgba(255,255,255,.14); }
.act.primary { background: var(--ink, #fff); color: var(--agent, #1b1838); }
.hide {
  pointer-events: auto; margin-left: 2px; border: 0; border-radius: 4px; cursor: pointer;
  padding: 3px 7px; font: inherit; color: var(--ink, #cfcaff); background: transparent; opacity: .8;
}
.hide:hover { background: rgba(127,127,127,.2); opacity: 1; }
`

export interface AgentBar {
  update: (agent: AgentOnTab | null) => void
  destroy: () => void
}

/** The text the bar shows, kept apart so tests can read it. */
/** Text colour that reads on the agent's colour: dark on light colours, white on dark. */
export function inkOn(hex: string): string {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex)
  if (!m) return '#ffffff'
  const n = Number.parseInt(m[1], 16)
  const lin = (c: number) => {
    const v = c / 255
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4
  }
  const lum =
    0.2126 * lin((n >> 16) & 255) +
    0.7152 * lin((n >> 8) & 255) +
    0.0722 * lin(n & 255)
  // White text needs 4.5:1; switch to near-black when white can't reach it.
  return 1.05 / (lum + 0.05) >= 4.5 ? '#ffffff' : '#1a1a1a'
}

/** After the name: what it is doing now while it works, else the task's name. */
export function agentBarDetail(agent: AgentOnTab): string {
  if (agent.paused) return ''
  if (agent.active && agent.step) return `· ${agent.step}`
  return agent.task ? `· ${agent.task}` : ''
}

export function agentBarText(agent: AgentOnTab): string {
  if (agent.paused) return `${agent.agent} is paused. You have this tab`
  return agent.active
    ? `${agent.agent} is driving this tab`
    : `${agent.agent} is using this tab`
}

export function createAgentBar(
  container: HTMLElement,
  onAction: (key: string, action: 'pause' | 'resume') => void = () => {},
): AgentBar {
  const frame = document.createElement('div')
  frame.className = 'frame'
  frame.hidden = true
  const bar = document.createElement('div')
  bar.className = 'bar'
  bar.hidden = true
  bar.setAttribute('role', 'status')
  const dot = document.createElement('span')
  dot.className = 'dot'
  const text = document.createElement('span')
  const task = document.createElement('span')
  task.className = 'task'
  const button = (label: string, primary = false) => {
    const el = document.createElement('button')
    el.type = 'button'
    el.className = primary ? 'act primary' : 'act'
    el.textContent = label
    return el
  }
  const pause = button('Pause')
  const takeOver = button('Take over', true)
  const resume = button('Hand back', true)
  const hide = document.createElement('button')
  hide.className = 'hide'
  hide.type = 'button'
  hide.textContent = 'Hide'
  hide.setAttribute('aria-label', 'Hide this bar')
  bar.append(dot, text, task, pause, takeOver, resume, hide)
  container.append(frame, bar)

  // Hidden by the person: stays hidden on this page until another agent or task shows up.
  let hiddenFor: string | null = null
  let shownFor: string | null = null
  let current: AgentOnTab | null = null
  hide.addEventListener('click', () => {
    hiddenFor = shownFor
    bar.hidden = true
    frame.hidden = true
  })
  // Pause and Take over both stop the agent; Take over says the tab is now the person's.
  pause.addEventListener(
    'click',
    () => current && onAction(current.key, 'pause'),
  )
  takeOver.addEventListener(
    'click',
    () => current && onAction(current.key, 'pause'),
  )
  resume.addEventListener(
    'click',
    () => current && onAction(current.key, 'resume'),
  )

  return {
    update(agent) {
      current = agent
      const id = agent ? `${agent.agent}|${agent.task ?? ''}` : null
      shownFor = id
      if (!agent || id === hiddenFor) {
        bar.hidden = true
        frame.hidden = true
        return
      }
      const color = agent.color ?? '#1b1838'
      for (const el of [bar, frame]) {
        el.style.setProperty('--agent', color)
        el.style.setProperty(
          '--agent-soft',
          `color-mix(in srgb, ${color} 55%, #ffffff)`,
        )
        el.style.setProperty('--ink', inkOn(color))
      }
      if (agent.paused || !agent.active)
        bar.style.setProperty('--ink', '#1a1a1a')
      text.textContent = agentBarText(agent)
      task.textContent = agentBarDetail(agent)
      bar.classList.toggle('idle', !agent.active)
      bar.classList.toggle('paused', !!agent.paused)
      pause.hidden = !!agent.paused
      takeOver.hidden = !!agent.paused
      resume.hidden = !agent.paused
      frame.hidden = !agent.active || !!agent.paused
      bar.hidden = false
    },
    destroy() {
      bar.remove()
      frame.remove()
    },
  }
}
