/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * The one Inbox: everything agents need from the person, in four lanes.
 *
 *   Approve  say yes or no to something an agent wants to do as you (pay, submit, send, sign up,
 *            more tokens). Money and submissions are approved one at a time.
 *   Do       only your hands can do it, in the page: a check, a sign-in, a code. "Show me" brings
 *            the tab forward and points at the exact box or button; the browser notices when it
 *            is done and the agent carries on by itself.
 *   Answer   a question about you, answered once into the answer bank.
 *   Updates  worth knowing, nothing to do (a reply arrived, a receipt). Never on the badge. If an
 *            agent wants to act on one, that is a separate Approve item.
 *
 * Nothing here says "error", "failed" or "blocked": the server words items as what is needed.
 * Keyboard: J and K move, Enter does the main action.
 */

import { CheckCircle2, Crosshair, ExternalLink } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import { Link, useSearchParams } from 'react-router'
import { Page } from '@/components/layout/Page'
import { PageHeader } from '@/components/layout/PageHeader'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { cn } from '@/lib/utils'
import { focusBrowserTab } from '@/modules/api/focus.hooks'
import {
  useAllowInbox,
  useDecide,
  useDecideBatch,
  useHandsoffLive,
  useShowItem,
} from '@/modules/handsoff/handsoff.api'
import {
  ago,
  byLane,
  LANES,
  REMEMBER_LABEL,
} from '@/modules/handsoff/handsoff.helpers'
import type {
  AllowItem,
  ItemDecision,
  Lane,
  Remember,
} from '@/modules/handsoff/handsoff.types'

export function Inbox() {
  useHandsoffLive()
  const inbox = useAllowInbox()
  const [params, setParams] = useSearchParams()
  const only = params.get('lane') as Lane | null
  const errand = params.get('errand')
  const items = useMemo(
    () =>
      (inbox.data?.groups ?? [])
        .flatMap((g) => g.items)
        .filter((item) => !errand || item.errand === errand),
    [inbox.data, errand],
  )
  const lanes = byLane(items)
  const shown = LANES.filter((l) => !only || l.lane === only)
  const flat = shown.flatMap((l) => lanes[l.lane])
  const [focus, setFocus] = useState(0)

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null
      if (target?.closest('input, textarea, select')) return
      if (event.key === 'j') setFocus((f) => Math.min(flat.length - 1, f + 1))
      if (event.key === 'k') setFocus((f) => Math.max(0, f - 1))
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [flat.length])

  return (
    <Page>
      <PageHeader
        title="Inbox"
        lede="Everything your agents need from you, in one place. Do your part and they carry on by themselves."
      />
      <div
        role="tablist"
        aria-label="Lanes"
        className="mb-5 flex flex-wrap gap-1.5"
      >
        <LaneTab
          label="All"
          count={items.filter((i) => i.lane !== 'updates').length}
          active={!only}
          onClick={() => setParams({})}
        />
        {LANES.map((l) => (
          <LaneTab
            key={l.lane}
            label={l.label}
            count={lanes[l.lane].length}
            active={only === l.lane}
            quiet={l.lane === 'updates'}
            onClick={() => setParams({ lane: l.lane })}
          />
        ))}
      </div>
      {errand && (
        <p className="mb-4 text-muted-foreground text-sm">
          Showing one errand's items.{' '}
          <button
            type="button"
            className="underline underline-offset-4"
            onClick={() => setParams({})}
          >
            Show everything
          </button>
        </p>
      )}
      {inbox.isSuccess && flat.length === 0 && (
        <div className="flex items-center gap-3 rounded-xl border border-dashed p-6">
          <CheckCircle2 className="size-5 text-emerald-600" />
          <p className="text-sm">Nothing needs you right now.</p>
        </div>
      )}
      <div className="grid gap-7">
        {shown.map(({ lane, label, lede }) =>
          lanes[lane].length === 0 ? null : (
            <LaneSection
              key={lane}
              lane={lane}
              label={label}
              lede={lede}
              items={lanes[lane]}
              focusedId={flat[focus]?.id}
            />
          ),
        )}
      </div>
    </Page>
  )
}

function LaneTab({
  label,
  count,
  active,
  quiet,
  onClick,
}: {
  label: string
  count: number
  active: boolean
  quiet?: boolean
  onClick: () => void
}) {
  return (
    <button
      type="button"
      role="tab"
      aria-selected={active}
      onClick={onClick}
      className={cn(
        'inline-flex items-center gap-1.5 rounded-full border px-3 py-1 text-sm',
        active
          ? 'border-primary bg-primary text-primary-foreground'
          : 'bg-card',
      )}
    >
      {label}
      {count > 0 && (
        <span
          className={cn(
            'rounded-full px-1.5 text-xs tabular-nums',
            active
              ? 'bg-background/20'
              : quiet
                ? 'bg-muted text-muted-foreground'
                : 'bg-amber-500/20 text-amber-800 dark:text-amber-200',
          )}
        >
          {count}
        </span>
      )}
    </button>
  )
}

function LaneSection({
  lane,
  label,
  lede,
  items,
  focusedId,
}: {
  lane: Lane
  label: string
  lede: string
  items: AllowItem[]
  focusedId?: string
}) {
  const batch = useDecideBatch()
  // Only approvals that may be decided together: never payments or submissions (they offer
  // "once" only and each one is read on its own), never hands-on items.
  const batchable =
    lane === 'approve' &&
    items.length > 1 &&
    items.every((i) => i.rememberOptions.length > 1)
  return (
    <section aria-label={label}>
      <header className="mb-2 flex flex-wrap items-baseline gap-3">
        <h2 className="font-semibold">{label}</h2>
        <span className="text-muted-foreground text-sm">{lede}</span>
        <span className="flex-1" />
        {batchable && (
          <Button
            size="sm"
            onClick={() =>
              batch.mutate({
                ids: items.map((i) => i.id),
                decision: { action: 'approve', remember: 'once' },
              })
            }
          >
            Approve all {items.length}
          </Button>
        )}
        {lane === 'updates' && (
          <Button
            size="sm"
            variant="ghost"
            onClick={() =>
              batch.mutate({
                ids: items.map((i) => i.id),
                decision: { action: 'done' },
              })
            }
          >
            Mark all seen
          </Button>
        )}
      </header>
      <div className="grid gap-2">
        {items.map((item) => (
          <ItemCard key={item.id} item={item} focused={focusedId === item.id} />
        ))}
      </div>
    </section>
  )
}

/** One item, with one main button. Shared with Home's needs-you strip and the errand page. */
export function ItemCard({
  item,
  focused = false,
  compact = false,
}: {
  item: AllowItem
  focused?: boolean
  compact?: boolean
}) {
  const decide = useDecide()
  const show = useShowItem()
  const [remember, setRemember] = useState<Remember | undefined>(
    item.rememberOptions[0],
  )
  const [answer, setAnswer] = useState('')
  const send = (decision: ItemDecision) =>
    decide.mutate({ id: item.id, decision })
  const handsOn =
    item.kind === 'check' || item.kind === 'sign_in' || item.kind === 'access'
  const isUpdate = item.lane === 'updates' || item.kind === 'update'
  const canShow = Boolean(item.browserTabId || item.page)

  const showMe = async () => {
    // The server brings the tab forward and rings the exact control; if it can't reach the
    // page, fall back to focusing the tab from the extension.
    const result = await show.mutateAsync(item.id).catch(() => null)
    if (result?.shown === 'no_tab' || !result) {
      if (item.browserTabId)
        await focusBrowserTab(item.browserTabId).catch(() => {})
      else if (item.url) window.open(item.url, '_blank')
    }
  }

  const main = async () => {
    if (isUpdate) {
      send({ action: 'done' })
      return
    }
    if (handsOn) {
      // The person does this in the live page; the browser notices when it clears.
      await showMe()
      if (item.kind === 'access') send({ action: 'done' })
      return
    }
    if (item.kind === 'answer') {
      if (!answer.trim()) return
      send({ action: 'approve', answer })
      return
    }
    send({ action: 'approve', remember })
  }

  useEffect(() => {
    if (!focused) return
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null
      if (
        event.key === 'Enter' &&
        !target?.closest('input, textarea, button, select')
      ) {
        void main()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  return (
    <article
      className={cn(
        'rounded-xl border bg-card p-4',
        focused && 'ring-2 ring-primary/40',
        item.state === 'later' && 'opacity-70',
        isUpdate && 'bg-muted/30',
      )}
    >
      <div className="flex flex-wrap items-start gap-3">
        <div className="min-w-0 flex-1">
          <h3 className="font-semibold">{item.headline}</h3>
          <p className="mt-0.5 text-muted-foreground text-xs">
            {item.agents.join(', ')}
            {item.waitingCount > 1 && ` · ${item.waitingCount} waiting on this`}
            {' · '}
            {ago(item.createdMs)}
            {item.site && ` · ${item.site}`}
          </p>
          {!compact && item.detail && (
            <p className="mt-2 text-sm">{item.detail}</p>
          )}
          {item.target?.name && item.kind === 'approve' && (
            <p className="mt-1 text-muted-foreground text-xs">
              On the page: the "{item.target.name}" {item.target.role ?? ''}
            </p>
          )}
        </div>
        {item.url && (
          <a
            href={item.url}
            target="_blank"
            rel="noreferrer"
            className="text-muted-foreground hover:text-foreground"
            aria-label="Open the page"
          >
            <ExternalLink className="size-4" />
          </a>
        )}
      </div>
      {!compact && item.values.length > 0 && (
        <dl className="mt-3 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 rounded-lg bg-muted/50 p-3 text-sm">
          {item.values.map((v) => (
            <div key={`${v.label}-${v.value}`} className="contents">
              <dt className="text-muted-foreground">{v.label}</dt>
              <dd className="whitespace-pre-wrap break-words">{v.value}</dd>
            </div>
          ))}
        </dl>
      )}
      {item.cannotUndo && (
        <p className="mt-2 font-medium text-rose-700 text-xs dark:text-rose-300">
          {item.cannotUndo}
        </p>
      )}
      {item.kind === 'answer' && (
        <Input
          className="mt-3"
          value={answer}
          onChange={(e) => setAnswer(e.target.value)}
          placeholder="Your answer (saved, so you're only asked once)"
        />
      )}
      <div className="mt-3 flex flex-wrap items-center gap-2">
        <Button
          variant={isUpdate ? 'outline' : 'default'}
          onClick={() => void main()}
          disabled={decide.isPending}
        >
          {handsOn && <Crosshair />}
          {handsOn ? 'Show me' : item.mainAction}
        </Button>
        {!handsOn && !isUpdate && canShow && (
          <Button
            variant="outline"
            onClick={() => void showMe()}
            disabled={show.isPending}
          >
            <Crosshair /> Show me
          </Button>
        )}
        {item.rememberOptions.length > 1 && !isUpdate && (
          <select
            className="h-9 rounded-md border bg-background px-2 text-sm"
            value={remember}
            onChange={(e) => setRemember(e.target.value as Remember)}
            aria-label="Remember this choice"
          >
            {item.rememberOptions.map((option) => (
              <option key={option} value={option}>
                {REMEMBER_LABEL[option]}
              </option>
            ))}
          </select>
        )}
        {handsOn && item.kind !== 'access' && (
          <Button variant="outline" onClick={() => send({ action: 'done' })}>
            I've done it
          </Button>
        )}
        {!isUpdate && (
          <Button variant="ghost" onClick={() => send({ action: 'later' })}>
            Later
          </Button>
        )}
        {!handsOn && !isUpdate && (
          <Button variant="ghost" onClick={() => send({ action: 'decline' })}>
            Decline
          </Button>
        )}
        {item.sessions[0] && !item.id.startsWith('help:') && (
          <Link
            to={`/audit/${encodeURIComponent(item.sessions[0])}/replay`}
            className="ml-auto text-muted-foreground text-xs underline-offset-4 hover:underline"
          >
            Replay what the agent did
          </Link>
        )}
      </div>
    </article>
  )
}
