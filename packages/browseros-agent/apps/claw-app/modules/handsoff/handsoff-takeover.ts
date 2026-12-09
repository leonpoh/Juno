/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Juno's items on BrowserOS's in-page takeover bar. When a tab has a pending "Do" item from
 * Juno's Inbox (a check, a sign-in, a site to open yourself), the same bar BrowserOS shows for
 * its own help requests appears on that tab, worded as what is needed, with Hand back. Hand back
 * marks the item done; for a check, the browser also clears it by itself once the box is passed.
 *
 * Runs in the background (which may reach the local server); the content script only renders.
 */

import type { TakeoverContext } from '@/modules/takeover/takeover.types'
import type { AllowInbox, AllowItem } from './handsoff.types'

const PREFIX = 'juno:'
const CACHE_TTL_MS = 1200

let cache: { at: number; items: AllowItem[] } | null = null

/** Whether a takeover session id is one of Juno's items. */
export function isJunoTakeover(sessionId: string): boolean {
  return sessionId.startsWith(PREFIX)
}

/** The bar's context for a Juno item: what is needed, never what broke. */
export function junoContextFor(
  items: AllowItem[],
  tabId: number,
): TakeoverContext | null {
  const item = items.find(
    (i) =>
      i.browserTabId === tabId &&
      i.state === 'pending' &&
      (i.lane === 'do' ||
        i.kind === 'check' ||
        i.kind === 'sign_in' ||
        i.kind === 'access'),
  )
  if (!item) return null
  return {
    sessionId: `${PREFIX}${item.id}`,
    agentLabel: item.agents[0] ?? 'Your agent',
    reason: item.headline,
    resumeHint:
      item.target?.hint ??
      'Do this here, then hand back. The agent carries on by itself.',
    site: item.site,
    requestedAt: item.createdMs,
  }
}

async function items(baseUrl: string, now: number): Promise<AllowItem[]> {
  if (cache && now - cache.at < CACHE_TTL_MS) return cache.items
  try {
    const response = await fetch(`${baseUrl}/api/v1/handsoff/allow`)
    if (!response.ok) return cache?.items ?? []
    const inbox = (await response.json()) as AllowInbox
    const all = (inbox.groups ?? []).flatMap((g) => g.items ?? [])
    cache = { at: now, items: all }
    return all
  } catch {
    return cache?.items ?? []
  }
}

/** The bar for this tab from Juno's Inbox, if any. */
export async function junoTakeoverForTab(
  resolveServerBaseUrl: () => Promise<string>,
  tabId: number,
  now = Date.now(),
): Promise<TakeoverContext | null> {
  const base = await resolveServerBaseUrl().catch(() => null)
  if (!base) return null
  return junoContextFor(await items(base, now), tabId)
}

/** Hand back: the person did their part. */
export async function resolveJunoTakeover(
  resolveServerBaseUrl: () => Promise<string>,
  sessionId: string,
): Promise<void> {
  const base = await resolveServerBaseUrl()
  const id = sessionId.slice(PREFIX.length)
  await fetch(`${base}/api/v1/handsoff/allow/${encodeURIComponent(id)}`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ action: 'done' }),
  })
  cache = null
}
