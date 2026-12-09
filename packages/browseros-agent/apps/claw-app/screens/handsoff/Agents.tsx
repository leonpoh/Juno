/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Agents: everyone driving Juno, as a tree. Each agent (an MCP client, by the name it reports)
 * shows what it spent today against its token allowance, its sub-agents underneath, and one
 * click to pause, resume or remove it. The browser enforces all of it: a paused agent's next
 * page action is refused, and pausing a parent stops its sub-agents, which can never have more
 * room than their parent. Each agent can be given its own browser profile. Rules for one agent live in Permissions; connecting a new agent is in
 * Connections.
 */

import { Pause, Play, Plug, ShieldCheck, Trash2, Undo2 } from 'lucide-react'
import { useState } from 'react'
import { Link } from 'react-router'
import { Page } from '@/components/layout/Page'
import { PageHeader } from '@/components/layout/PageHeader'
import { Button, buttonVariants } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { cn } from '@/lib/utils'
import {
  useAgentChange,
  useAgents,
  useHandsoffLive,
} from '@/modules/handsoff/handsoff.api'
import { ago, formatTokens } from '@/modules/handsoff/handsoff.helpers'
import type { AgentView } from '@/modules/handsoff/handsoff.types'
import { BrowserProfilePicker } from './BrowserProfilePicker'

export function Agents() {
  useHandsoffLive()
  const agents = useAgents()
  const roster = agents.data?.agents ?? []
  const byName = new Map(roster.map((a) => [a.name.toLowerCase(), a]))
  const tops = roster.filter((a) => !a.parent && !a.removed)
  // Removed agents stay restorable, folded away below the ones working for you.
  const removed = roster.filter((a) => !a.parent && a.removed)
  return (
    <Page>
      <PageHeader
        title="Agents"
        lede="Everyone working for you, and what each may spend. Pausing an agent pauses its sub-agents too."
        actions={
          <Link to="/mcp" className={buttonVariants({ variant: 'outline' })}>
            <Plug /> Connect an agent
          </Link>
        }
      />
      {agents.isSuccess && tops.length === 0 && (
        <div className="rounded-xl border border-dashed p-8 text-center">
          <p className="font-medium">No agents yet</p>
          <p className="mt-1 text-muted-foreground text-sm">
            An agent appears here the first time it uses Juno. Connect one in
            Connections.
          </p>
        </div>
      )}
      <div className="grid gap-3">
        {tops.map((agent) => (
          <AgentTree key={agent.name} agent={agent} byName={byName} depth={0} />
        ))}
      </div>
      {removed.length > 0 && (
        <details className="mt-6">
          <summary className="cursor-pointer text-muted-foreground text-sm">
            Removed ({removed.length})
          </summary>
          <div className="mt-3 grid gap-3">
            {removed.map((agent) => (
              <AgentTree
                key={agent.name}
                agent={agent}
                byName={byName}
                depth={0}
              />
            ))}
          </div>
        </details>
      )}
    </Page>
  )
}

function AgentTree({
  agent,
  byName,
  depth,
}: {
  agent: AgentView
  byName: Map<string, AgentView>
  depth: number
}) {
  return (
    <div className={cn(depth > 0 && 'ml-6 border-l pl-4')}>
      <AgentRow agent={agent} />
      {agent.children.map((child) => {
        const view = byName.get(child.toLowerCase())
        return view ? (
          <div key={child} className="mt-2">
            <AgentTree agent={view} byName={byName} depth={depth + 1} />
          </div>
        ) : null
      })}
    </div>
  )
}

function AgentRow({ agent }: { agent: AgentView }) {
  const change = useAgentChange()
  const [editing, setEditing] = useState(false)
  const [limit, setLimit] = useState(
    agent.limits.perDay ? String(agent.limits.perDay) : '',
  )
  const allowance = agent.allowanceToday
  const status = agent.removed
    ? 'Removed'
    : agent.paused
      ? 'Paused'
      : agent.stopped
        ? 'Waiting on you'
        : 'Active'
  const act = (action: 'pause' | 'resume' | 'remove' | 'restore') =>
    change.mutate({ name: agent.name, action })
  return (
    <article className="rounded-xl border bg-card p-4">
      <header className="flex flex-wrap items-center gap-3">
        <span
          className={cn(
            'rounded-full px-2 py-0.5 font-medium text-xs ring-1',
            status === 'Active' &&
              'bg-sky-500/15 text-sky-700 ring-sky-500/40 dark:text-sky-300',
            status === 'Paused' &&
              'bg-zinc-500/15 text-zinc-700 ring-zinc-500/40 dark:text-zinc-300',
            status === 'Waiting on you' &&
              'bg-amber-500/15 text-amber-700 ring-amber-500/40 dark:text-amber-300',
            status === 'Removed' &&
              'bg-rose-500/15 text-rose-700 ring-rose-500/40 dark:text-rose-300',
          )}
        >
          {status}
        </span>
        <h3 className="font-semibold">
          {agent.parent
            ? agent.name.slice(agent.parent.length + 1)
            : agent.name}
        </h3>
        {agent.parent && (
          <span className="text-muted-foreground text-xs">
            sub-agent of {agent.parent}
          </span>
        )}
        <span className="flex-1" />
        <span className="text-muted-foreground text-xs">
          last active {ago(agent.lastSeenMs)}
        </span>
      </header>
      {agent.stopped && !agent.paused && !agent.removed && (
        <p className="mt-2 text-amber-700 text-sm dark:text-amber-300">
          {allowance && agent.tokensToday >= allowance
            ? "Out of tokens for today, so it's waiting. "
            : 'Waiting: its parent agent is paused or out of tokens. '}
          <Link
            to="/inbox?lane=approve"
            className="underline underline-offset-4"
          >
            Allow more in the Inbox
          </Link>
        </p>
      )}
      <TokenUse agent={agent} />
      <BrowserProfilePicker agent={agent.name} parent={agent.parent} />
      <div className="mt-3 flex flex-wrap items-center gap-2">
        {agent.removed ? (
          <Button size="sm" variant="outline" onClick={() => act('restore')}>
            <Undo2 /> Restore
          </Button>
        ) : agent.paused ? (
          <Button size="sm" variant="outline" onClick={() => act('resume')}>
            <Play /> Resume
          </Button>
        ) : (
          <Button size="sm" variant="outline" onClick={() => act('pause')}>
            <Pause /> Pause
          </Button>
        )}
        <Button size="sm" variant="ghost" onClick={() => setEditing(!editing)}>
          Daily token limit
        </Button>
        <Link
          to={`/permissions?agent=${encodeURIComponent(agent.name)}`}
          className={buttonVariants({ size: 'sm', variant: 'ghost' })}
        >
          <ShieldCheck /> Rules for this agent
        </Link>
        <span className="flex-1" />
        {!agent.removed && (
          <Button
            size="sm"
            variant="ghost"
            className="text-rose-700 dark:text-rose-300"
            onClick={() => act('remove')}
          >
            <Trash2 /> Remove
          </Button>
        )}
      </div>
      {editing && (
        <form
          className="mt-3 flex flex-wrap items-end gap-2"
          onSubmit={(event) => {
            event.preventDefault()
            const value = Number.parseInt(limit.replaceAll(/[,_ ]/g, ''), 10)
            change.mutate({
              name: agent.name,
              action: 'limits',
              tokensPerDay: Number.isFinite(value) && value > 0 ? value : null,
            })
            setEditing(false)
          }}
        >
          <label htmlFor={`limit-${agent.name}`} className="grid gap-1 text-xs">
            Tokens per day (empty for no limit of its own
            {agent.parent ? "; its parent's still applies" : ''})
            <Input
              id={`limit-${agent.name}`}
              inputMode="numeric"
              value={limit}
              onChange={(e) => setLimit(e.target.value)}
              placeholder="2,000,000"
            />
          </label>
          <Button type="submit" size="sm">
            Save
          </Button>
        </form>
      )}
    </article>
  )
}

/** Tokens today against the allowance in force (the tightest along the tree). */
function TokenUse({ agent }: { agent: AgentView }) {
  const allowance = agent.allowanceToday
  const share = allowance ? Math.min(1, agent.tokensToday / allowance) : 0
  return (
    <div className="mt-3 grid gap-1">
      <div className="flex flex-wrap items-baseline gap-2 text-sm">
        <span className="font-medium tabular-nums">
          {formatTokens(agent.tokensToday)}
        </span>
        <span className="text-muted-foreground">
          tokens today
          {allowance ? ` of ${formatTokens(allowance)}` : ', no limit'}
        </span>
        {agent.unmeteredToday > 0 && (
          <span className="text-muted-foreground text-xs">
            + {formatTokens(agent.unmeteredToday)} on a subscription (not
            metered here)
          </span>
        )}
      </div>
      {allowance ? (
        <div className="h-1.5 overflow-hidden rounded-full bg-muted">
          <div
            className={cn(
              'h-full rounded-full transition-all',
              share >= 1
                ? 'bg-rose-500'
                : share > 0.8
                  ? 'bg-amber-500'
                  : 'bg-sky-500',
            )}
            style={{ width: `${share * 100}%` }}
          />
        </div>
      ) : null}
    </div>
  )
}
