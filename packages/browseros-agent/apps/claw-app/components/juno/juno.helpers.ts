/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Plain-words helpers shared by the redesigned Juno screens.
 */

import type { SessionSummary } from '@browseros/claw-api'

/** The four states every agent and task is shown in. */
export type JunoState = 'working' | 'needs-you' | 'paused' | 'done'

/** "practice-shop-check" reads as "Practice shop check"; "Session on x.com" is no name. */
export function taskTitle(
  name: string | undefined,
  fallback = 'Untitled task',
): string {
  const raw = (name ?? '').trim()
  if (!raw || /^session on /i.test(raw)) return fallback
  const words = /^[a-z0-9]+(-[a-z0-9]+)+$/.test(raw)
    ? raw.replaceAll('-', ' ')
    : raw
  return words.charAt(0).toUpperCase() + words.slice(1)
}

/** A live session's state, for its pill, dot and status line. */
export function sessionState(session: SessionSummary): JunoState {
  if (session.live?.helpRequest) return 'needs-you'
  if (session.status !== 'live') return 'done'
  return session.live?.state === 'active' ? 'working' : 'paused'
}

/** One short line on what a live session is doing now. */
export function sessionStatusLine(session: SessionSummary): string {
  const state = sessionState(session)
  if (state === 'needs-you') return 'Needs you'
  const tab = session.live?.browserTabs?.[0]
  const site = tab ? siteName(tab.url) : session.site
  if (state === 'working') return site ? `Working on ${site}` : 'Working'
  if (state === 'paused') return site ? `Waiting on ${site}` : 'Waiting'
  return 'Done'
}

/** "https://www.grab.careers/apply" reads as "grab.careers". */
export function siteName(url: string | undefined): string {
  if (!url) return ''
  try {
    return new URL(url).hostname.replace(/^www\./, '')
  } catch {
    return ''
  }
}

/** Colours of the four states, from the build spec. */
export const STATE_STYLE: Record<
  JunoState,
  { pill: string; text: string; dot: string; label: string }
> = {
  working: {
    pill: '#EEEBFF',
    text: '#4334B8',
    dot: '#5B4BDB',
    label: 'Working',
  },
  'needs-you': {
    pill: '#FFE7C2',
    text: '#7A4300',
    dot: '#E08A00',
    label: 'Needs you',
  },
  paused: { pill: '#ECEAE5', text: '#3B3D45', dot: '#8A8D96', label: 'Paused' },
  done: { pill: '#E3F4EC', text: '#1E6B47', dot: '#2E9E6A', label: 'Done' },
}

/**
 * Some asks are really "go and add something": a card so the agent can pay, or your CV and
 * details so it can apply. Those get a button that takes you there, not Allow.
 */
export function askShortcut(item: {
  headline: string
  detail?: string
}): { label: string; to: string } | null {
  const text = `${item.headline} ${item.detail ?? ''}`.toLowerCase()
  if (
    /\b(add|save) (a |your |another )?(payment |credit |debit )?card\b|\bno (saved |payment )?card\b/.test(
      text,
    )
  )
    return { label: 'Add a card', to: '/spending' }
  if (/\b(cv|résumé|resume|contact details|your details|vault)\b/.test(text))
    return { label: 'Open Vault', to: '/vault' }
  return null
}

/** "look at the practice shop" reads as "Look at the practice shop". */
export function sentence(text: string | undefined): string {
  const t = (text ?? '').trim()
  return t ? t.charAt(0).toUpperCase() + t.slice(1) : ''
}

/** "claude-code", "Claude Code" and "claude" are all Claude. */
export function agentNames(agents: string[]): string {
  const names = agents.map((a) =>
    a
      .toLowerCase()
      .replace(/[^a-z]/g, '')
      .startsWith('claude')
      ? 'Claude'
      : a,
  )
  return [...new Set(names)].join(', ') || 'Your agent'
}
