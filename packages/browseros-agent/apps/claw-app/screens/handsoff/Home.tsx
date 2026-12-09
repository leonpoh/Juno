/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Home: what is happening now. At the top, the needs-you strip: the few things only the person
 * can do, each with its main button and "Show me". Then one card per errand, sorted by what
 * needs the person (needs you, working, parked, stopped, done), each readable in under five
 * seconds; an errand opens its own page (its agents, its asks, and for a job search the job
 * board). Below, the glance wall shows a live thumbnail of every agent's page. Pause, redirect,
 * stop and take over are one click from here, and one button stops them all.
 */

import {
  ArrowRight,
  BriefcaseBusiness,
  Hand,
  Inbox,
  OctagonX,
  Pause,
  Play,
  Send,
  Trash2,
} from 'lucide-react'
import { useState } from 'react'
import { Link, useNavigate } from 'react-router'
import { Page } from '@/components/layout/Page'
import { PageHeader } from '@/components/layout/PageHeader'
import { Button, buttonVariants } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { cn } from '@/lib/utils'
import { apiBaseUrl } from '@/modules/api/client'
import {
  useAllowInbox,
  useErrandAction,
  useHandsoffLive,
  useJobs,
  useMission,
  useStopAll,
} from '@/modules/handsoff/handsoff.api'
import {
  ago,
  budgetLeft,
  byLane,
  errandProgress,
} from '@/modules/handsoff/handsoff.helpers'
import type { AgentStatus, ErrandCard } from '@/modules/handsoff/handsoff.types'
import { ComingUp } from './ComingUp'
import { ItemCard } from './Inbox'
import { StatusPill } from './StatusPill'
import { Watching } from './Watching'

export function Home() {
  useHandsoffLive()
  const mission = useMission()
  const stopAll = useStopAll()
  const navigate = useNavigate()
  const errands = mission.data?.errands ?? []
  const open = errands.filter((e) => e.status !== 'done')
  const done = errands.filter((e) => e.status === 'done')
  const needsYou = mission.data?.needsYou ?? 0
  return (
    <Page>
      <PageHeader
        title="Home"
        lede="What your agents are doing, and the few things only you can do."
        actions={
          <div className="flex items-center gap-2">
            <Button
              variant={needsYou > 0 ? 'default' : 'outline'}
              onClick={() => navigate('/inbox')}
            >
              <Inbox />
              Inbox
              {needsYou > 0 && (
                <span className="ml-1 rounded-full bg-background/20 px-1.5 text-xs">
                  {needsYou}
                </span>
              )}
            </Button>
            <Button
              variant="destructive"
              disabled={open.length === 0 || stopAll.isPending}
              onClick={() => stopAll.mutate(undefined)}
            >
              <OctagonX />
              Stop all
            </Button>
          </div>
        }
      />
      {mission.isError && (
        <p className="text-muted-foreground text-sm">
          Juno's service isn't answering yet. It starts with the browser.
        </p>
      )}
      <NeedsYouStrip />
      {mission.isSuccess && errands.length === 0 && <EmptyState />}
      <section aria-label="Errands" className="grid gap-3">
        {open.map((errand) => (
          <ErrandCardView key={errand.id} errand={errand} />
        ))}
      </section>
      <LooseJobs errands={errands} />
      <ComingUp />
      <Watching />
      {open.some((e) => e.agents.length > 0) && <GlanceWall errands={open} />}
      {done.length > 0 && (
        <section aria-label="Done" className="mt-8 grid gap-3">
          <h2 className="font-semibold text-muted-foreground text-sm">Done</h2>
          {done.map((errand) => (
            <ErrandCardView key={errand.id} errand={errand} />
          ))}
        </section>
      )}
    </Page>
  )
}

/** Jobs found outside any errand still need a way in: a quiet link to the board. */
function LooseJobs({ errands }: { errands: ErrandCard[] }) {
  const jobs = useJobs()
  const ids = new Set(errands.map((e) => e.id))
  const loose = Object.values(jobs.data?.jobs ?? {}).filter(
    (job) => !job.errand || !ids.has(job.errand),
  )
  if (loose.length === 0) return null
  return (
    <Link
      to="/jobs"
      className="mt-3 inline-flex items-center gap-2 text-muted-foreground text-sm underline-offset-4 hover:underline"
    >
      <BriefcaseBusiness className="size-4" /> Job board ({loose.length}{' '}
      {loose.length === 1 ? 'role' : 'roles'})
    </Link>
  )
}

const STRIP_SIZE = 3

/**
 * The needs-you strip: the oldest few Approve, Do and Answer items, decided right here. Updates
 * never appear; the rest wait in the Inbox.
 */
function NeedsYouStrip() {
  const inbox = useAllowInbox()
  const items = (inbox.data?.groups ?? []).flatMap((g) => g.items)
  const lanes = byLane(items.filter((item) => item.state === 'pending'))
  const urgent = [...lanes.approve, ...lanes.do, ...lanes.answer]
  if (urgent.length === 0) return null
  return (
    <section
      aria-label="Needs you"
      className="mb-6 rounded-2xl border border-amber-500/40 bg-amber-500/5 p-4"
    >
      <header className="mb-3 flex items-center gap-2">
        <Hand className="size-4 text-amber-700 dark:text-amber-300" />
        <h2 className="font-semibold">Needs you</h2>
        <span className="text-muted-foreground text-sm">
          {urgent.length} {urgent.length === 1 ? 'thing' : 'things'}
        </span>
        <span className="flex-1" />
        {urgent.length > STRIP_SIZE && (
          <Link
            to="/inbox"
            className="inline-flex items-center gap-1 text-sm underline-offset-4 hover:underline"
          >
            All in Inbox <ArrowRight className="size-3.5" />
          </Link>
        )}
      </header>
      <div className="grid gap-2">
        {urgent.slice(0, STRIP_SIZE).map((item) => (
          <ItemCard key={item.id} item={item} compact />
        ))}
      </div>
    </section>
  )
}

function EmptyState() {
  return (
    <div className="rounded-xl border border-dashed p-8 text-center">
      <p className="font-medium">No errands yet</p>
      <p className="mt-1 text-muted-foreground text-sm">
        Ask your agent for an errand, for example "find 10 product roles in
        Singapore that fit my CV and apply to the best ones". It reports here as
        it works, and asks you in the Inbox.
      </p>
    </div>
  )
}

export function ErrandCardView({ errand }: { errand: ErrandCard }) {
  const [expanded, setExpanded] = useState(false)
  const [redirect, setRedirect] = useState('')
  const action = useErrandAction()
  const jobs = useJobs()
  const progress = errandProgress(errand)
  const left = budgetLeft(errand)
  const hasJobs = Object.values(jobs.data?.jobs ?? {}).some(
    (job) => job.errand === errand.id,
  )
  const finished = errand.status === 'done'
  return (
    <article
      className={cn(
        'rounded-xl border bg-card p-4 shadow-xs',
        errand.status === 'needs_you' && 'border-amber-500/50',
      )}
    >
      <header className="flex flex-wrap items-center gap-3">
        <StatusPill status={errand.status} label={errand.statusLabel} />
        <h3 className="min-w-0 flex-1 truncate font-semibold">
          <Link
            to={`/errands/${encodeURIComponent(errand.id)}`}
            className="underline-offset-4 hover:underline"
          >
            {errand.goal}
          </Link>
        </h3>
        {progress && (
          <span className="text-muted-foreground text-sm tabular-nums">
            {progress.done} of {progress.total}
          </span>
        )}
        <span className="text-muted-foreground text-xs">
          {ago(errand.updatedMs)}
        </span>
      </header>
      <p className="mt-2 text-sm">{errand.line}</p>
      {progress && (
        <div className="mt-3 h-1.5 overflow-hidden rounded-full bg-muted">
          <div
            className="h-full rounded-full bg-sky-500 transition-all"
            style={{ width: `${(progress.done / progress.total) * 100}%` }}
          />
        </div>
      )}
      <div className="mt-3 flex flex-wrap items-center gap-2 text-xs">
        {errand.needsYou > 0 && (
          <Link
            to={`/inbox?errand=${encodeURIComponent(errand.id)}`}
            className="inline-flex items-center gap-1 rounded-full bg-amber-500/15 px-2 py-1 font-medium text-amber-800 dark:text-amber-200"
          >
            <Hand className="size-3" /> Needs you ({errand.needsYou})
          </Link>
        )}
        <span className="text-muted-foreground">
          {errand.agents.length} agent{errand.agents.length === 1 ? '' : 's'} ·{' '}
          {errand.minutesUsed} min · budget {Math.round(left * 100)}% left
        </span>
        <span className="flex-1" />
        {hasJobs && (
          <Link
            to={`/jobs?errand=${encodeURIComponent(errand.id)}`}
            className={buttonVariants({ size: 'sm', variant: 'outline' })}
          >
            <BriefcaseBusiness /> Job board
          </Link>
        )}
        {!finished && (
          <>
            {errand.paused || errand.stoppedReason ? (
              <Button
                size="sm"
                variant="outline"
                onClick={() =>
                  action.mutate({ id: errand.id, action: 'resume' })
                }
              >
                <Play /> Continue
              </Button>
            ) : (
              <Button
                size="sm"
                variant="outline"
                onClick={() =>
                  action.mutate({ id: errand.id, action: 'pause' })
                }
              >
                <Pause /> Pause
              </Button>
            )}
            {!errand.stoppedReason && (
              <Button
                size="sm"
                variant="ghost"
                onClick={() => action.mutate({ id: errand.id, action: 'stop' })}
              >
                Stop
              </Button>
            )}
          </>
        )}
        {(finished || errand.stoppedReason) && (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => action.mutate({ id: errand.id, action: 'remove' })}
          >
            <Trash2 /> Remove
          </Button>
        )}
        <Button
          size="sm"
          variant="ghost"
          onClick={() => setExpanded(!expanded)}
        >
          {expanded ? 'Less' : 'Details'}
        </Button>
      </div>
      {expanded && (
        <div className="mt-4 grid gap-4 border-t pt-4">
          {errand.agents.map((agent) => (
            <AgentDetail key={agent.session} agent={agent} />
          ))}
          {errand.proof.length > 0 && (
            <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
              {errand.proof.map((p) => (
                <div key={`${p.label}-${p.value}`} className="contents">
                  <dt className="text-muted-foreground">{p.label}</dt>
                  <dd className="break-all">{p.value}</dd>
                </div>
              ))}
            </dl>
          )}
          {!finished && (
            <form
              className="flex gap-2"
              onSubmit={(event) => {
                event.preventDefault()
                if (!redirect.trim()) return
                action.mutate({ id: errand.id, action: 'redirect', redirect })
                setRedirect('')
              }}
            >
              <Input
                value={redirect}
                onChange={(event) => setRedirect(event.target.value)}
                placeholder="Redirect, e.g. skip roles that need relocation"
              />
              <Button type="submit" variant="outline">
                <Send /> Send
              </Button>
            </form>
          )}
        </div>
      )}
    </article>
  )
}

/** Agent detail: intent first, a plain-words timeline, sites touched, and proof one click away. */
export function AgentDetail({ agent }: { agent: AgentStatus }) {
  return (
    <div className="grid gap-2">
      <div className="flex flex-wrap items-baseline gap-2">
        <span className="font-medium">{agent.agent}</span>
        <span className="text-muted-foreground text-sm">{agent.goal}</span>
        <span className="flex-1" />
        <Link
          to={`/audit/${encodeURIComponent(agent.session)}`}
          className="text-primary text-xs underline-offset-4 hover:underline"
        >
          Replay and every step
        </Link>
      </div>
      <p className="text-sm">Now: {agent.step}</p>
      {agent.blocker && (
        <p className="text-amber-700 text-sm dark:text-amber-300">
          Waiting on you: {agent.blocker.kind}
          {agent.blocker.site ? ` on ${agent.blocker.site}` : ''}
          {agent.blocker.whatIsWaiting
            ? ` (${agent.blocker.whatIsWaiting})`
            : ''}
        </p>
      )}
      {agent.sites.length > 0 && (
        <p className="text-muted-foreground text-xs">
          Sites: {agent.sites.join(', ')}
        </p>
      )}
      <ol className="grid gap-1 border-l pl-3 text-muted-foreground text-xs">
        {[...agent.timeline]
          .reverse()
          .slice(0, 12)
          .map((step) => (
            <li key={`${step.atMs}-${step.step}`}>
              <span className="tabular-nums">{ago(step.atMs)}</span> ·{' '}
              {step.step}
            </li>
          ))}
      </ol>
    </div>
  )
}

/**
 * Glance wall: live thumbnails of every agent's page, colour-coded by status, with a one-line
 * status. Clicking opens the agent's task page, where the person can watch and take over.
 */
function GlanceWall({ errands }: { errands: ErrandCard[] }) {
  const base = apiBaseUrl()
  const tick = Math.floor(Date.now() / 5000)
  const tiles = errands.flatMap((errand) =>
    errand.agents.map((agent) => ({ errand, agent })),
  )
  return (
    <section aria-label="Glance wall" className="mt-8">
      <h2 className="mb-3 font-semibold text-muted-foreground text-sm">
        Glance wall
      </h2>
      <div className="grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-3">
        {tiles.map(({ errand, agent }) => (
          <Link
            key={agent.session}
            to={`/audit/${encodeURIComponent(agent.session)}`}
            className={cn(
              'group relative overflow-hidden rounded-lg border ring-2 ring-transparent',
              errand.status === 'needs_you' && 'ring-amber-500/60',
              errand.status === 'working' && 'ring-sky-500/40',
              errand.status === 'stopped' && 'ring-rose-500/40',
            )}
          >
            <img
              alt=""
              className="aspect-video w-full bg-muted object-cover object-top"
              src={`${base}/api/v1/sessions/${encodeURIComponent(agent.session)}/preview?t=${tick}`}
            />
            {errand.status === 'needs_you' && (
              <span className="absolute top-2 right-2 rounded-full bg-amber-500 px-2 py-0.5 font-semibold text-[11px] text-white">
                Needs you
              </span>
            )}
            <div className="p-2">
              <p className="truncate font-medium text-xs">{agent.agent}</p>
              <p className="truncate text-muted-foreground text-xs">
                {agent.step}
              </p>
            </div>
          </Link>
        ))}
      </div>
    </section>
  )
}
