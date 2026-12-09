/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Live now: a tile for every tab an agent is using, with a fresh picture of the page, a
 * coloured status line, what it is doing, and Watch, Pause or Resume, and Take over.
 */

import type { SessionSummary } from '@browseros/claw-api'
import { Link } from 'react-router'
import { Button } from '@/components/ui/button'
import { useApiBaseUrl, useLiveSessions } from '@/modules/api/audit.hooks'
import { focusBrowserTab } from '@/modules/api/focus.hooks'
import { useAgentChange, useAgents } from '@/modules/handsoff/handsoff.api'
import { AgentAvatar, SectionLabel } from './JunoParts'
import {
  STATE_STYLE,
  sentence,
  sessionState,
  sessionStatusLine,
  siteName,
  taskTitle,
} from './juno.helpers'

/** Agents are paused by their top name ("claude-code" and "Claude" are one agent). */
function rosterKey(session: SessionSummary): string {
  const raw = (session.slug || session.label || '').toLowerCase()
  return raw.replace(/[^a-z0-9]/g, '').startsWith('claude') ? 'claude' : raw
}

export function LiveNow() {
  const live = useLiveSessions({ refetchInterval: 5000 })
  const sessions = live.data?.items ?? []
  if (sessions.length === 0) return null
  return (
    <section aria-label="Live now" className="mt-8">
      <div className="mb-3 flex items-baseline gap-3">
        <SectionLabel>Live now</SectionLabel>
        <span className="text-[13.5px] text-ink-3">
          Click a tile to watch or take over
        </span>
      </div>
      <div className="grid gap-4 md:grid-cols-2">
        {sessions.map((session) => (
          <LiveTile key={session.sessionId} session={session} />
        ))}
      </div>
    </section>
  )
}

function LiveTile({ session }: { session: SessionSummary }) {
  const agents = useAgents()
  const change = useAgentChange()
  const key = rosterKey(session)
  const paused =
    agents.data?.agents.find((a) => a.name.toLowerCase() === key)?.paused ??
    false
  const state = paused ? 'paused' : sessionState(session)
  const style = STATE_STYLE[state]
  const tab = session.live?.browserTabs?.[0]
  const base = useApiBaseUrl()
  const tick = Math.floor(Date.now() / 5000)
  const preview =
    base &&
    `${base}/api/v1/sessions/${encodeURIComponent(session.sessionId)}/preview?t=${tick}`
  const watch = () => {
    if (tab) void focusBrowserTab(tab.browserTabId).catch(() => {})
  }
  return (
    <article className="overflow-hidden rounded-[14px] border border-line bg-card">
      <button
        type="button"
        onClick={watch}
        disabled={!tab}
        className="relative block w-full bg-paper text-left outline-none focus-visible:ring-2 focus-visible:ring-violet"
        aria-label={`Watch ${taskTitle(session.name, 'this task')}`}
      >
        <span className="absolute top-3 left-4 z-10 rounded bg-card/85 px-1.5 font-mono text-[12px] text-ink-3">
          {siteName(tab?.url) || session.site}
        </span>
        <img
          alt=""
          src={preview || undefined}
          className="aspect-[16/8] w-full object-cover object-top"
          onLoad={(event) => {
            event.currentTarget.style.visibility = 'visible'
          }}
          onError={(event) => {
            event.currentTarget.style.visibility = 'hidden'
          }}
        />
        {paused && (
          <span className="absolute inset-0 grid place-items-center">
            <span className="rounded-full border border-line bg-card px-3 py-1 text-[13px] text-ink-2">
              Paused by you
            </span>
          </span>
        )}
      </button>
      <div className="h-[3px]" style={{ background: style.dot }} />
      <div className="p-4">
        <h3 className="flex items-center gap-2 font-semibold text-[16px] text-ink">
          <AgentAvatar size={20} />
          <Link
            to={`/audit/${encodeURIComponent(session.sessionId)}`}
            className="truncate underline-offset-4 hover:underline"
          >
            {taskTitle(session.name, session.taskSummary ?? 'Task')}
          </Link>
        </h3>
        <p className="mt-1 truncate text-[14px]" style={{ color: style.text }}>
          {paused
            ? 'Paused. Nothing happens until you resume.'
            : sentence(session.taskSummary) || sessionStatusLine(session)}
        </p>
        <div className="mt-3 flex flex-wrap gap-2">
          <Button onClick={watch} disabled={!tab}>
            Watch
          </Button>
          <Button
            variant="outline"
            onClick={() =>
              change.mutate({ name: key, action: paused ? 'resume' : 'pause' })
            }
          >
            {paused ? 'Resume' : 'Pause'}
          </Button>
          {!paused && (
            <Button
              variant="outline"
              onClick={() => {
                change.mutate({ name: key, action: 'pause' })
                watch()
              }}
            >
              Take over
            </Button>
          )}
        </div>
      </div>
    </article>
  )
}
