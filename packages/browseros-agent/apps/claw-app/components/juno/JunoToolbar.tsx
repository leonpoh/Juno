/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * The strip at the top of every Juno page: how many agents are working, the Inbox with its
 * count (amber only when something needs you), and Stop all.
 */

import { CircleStop, Inbox } from 'lucide-react'
import { Link } from 'react-router'
import { cn } from '@/lib/utils'
import { useLiveSessions } from '@/modules/api/audit.hooks'
import {
  useAgentChange,
  useAgents,
  useAllowInbox,
  useStopAll,
} from '@/modules/handsoff/handsoff.api'
import { StatePill } from './JunoParts'

export function JunoToolbar() {
  const live = useLiveSessions({ refetchInterval: 5000 })
  const inbox = useAllowInbox()
  const stopAll = useStopAll()
  const agents = useAgents()
  const change = useAgentChange()
  const sessions = live.data?.items ?? []
  const working = sessions.filter((s) => s.live?.state === 'active').length
  const needsYou = inbox.data?.needsYou ?? 0
  return (
    <div className="flex items-center justify-end gap-2 px-6 pt-4">
      {working > 0 && (
        <StatePill state="working">
          {working} {working === 1 ? 'agent' : 'agents'} working
        </StatePill>
      )}
      <Link
        to="/inbox"
        className={cn(
          'inline-flex h-9 items-center gap-2 rounded-[9px] border px-3 font-medium text-[14px] outline-none focus-visible:ring-2 focus-visible:ring-violet',
          needsYou > 0
            ? 'border-amber-line bg-amber-tint text-amber-ink'
            : 'border-line bg-card text-ink-2',
        )}
      >
        <Inbox aria-hidden className="size-4" />
        Inbox
        {needsYou > 0 && (
          <span className="rounded-full bg-amber px-1.5 font-semibold text-[12px] text-white tabular-nums">
            {needsYou}
          </span>
        )}
      </Link>
      <button
        type="button"
        disabled={sessions.length === 0 || stopAll.isPending}
        onClick={() => {
          // Stops every errand, and pauses every agent so chat tasks stop too. Each one
          // carries on with Resume on Home or on Agents.
          stopAll.mutate(undefined)
          for (const agent of agents.data?.agents ?? []) {
            if (!agent.paused && !agent.removed && !agent.parent)
              change.mutate({ name: agent.name, action: 'pause' })
          }
        }}
        className="inline-flex h-9 items-center gap-2 rounded-[9px] border border-line bg-card px-3 font-medium text-[14px] text-stop outline-none focus-visible:ring-2 focus-visible:ring-stop disabled:opacity-45"
      >
        <CircleStop aria-hidden className="size-4" />
        Stop all
      </button>
    </div>
  )
}
