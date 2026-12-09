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

import {
  CheckCircle2,
  ChevronRight,
  Crosshair,
  ExternalLink,
  Lock,
} from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import { Link, useNavigate, useSearchParams } from 'react-router'
import {
  JunoPageTitle,
  SectionLabel,
  StateDot,
  StatePill,
} from '@/components/juno/JunoParts'
import {
  agentNames,
  askShortcut,
  type JunoState,
  sentence,
} from '@/components/juno/juno.helpers'
import { Page } from '@/components/layout/Page'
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
  useSteps,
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
  const errand = params.get('errand')
  const items = useMemo(
    () =>
      (inbox.data?.groups ?? [])
        .flatMap((g) => g.items)
        .filter((item) => !errand || item.errand === errand),
    [inbox.data, errand],
  )
  const lanes = byLane(items)
  const order: Lane[] = ['do', 'approve', 'answer', 'updates']
  const flat = order.flatMap((lane) => lanes[lane])
  const wanted = params.get('item')
  const selected = flat.find((i) => i.id === wanted) ?? flat[0]
  const needsYou = flat.filter(
    (i) => i.lane !== 'updates' && i.state === 'pending',
  ).length

  const select = (id: string) => {
    const next = new URLSearchParams(params)
    next.set('item', id)
    setParams(next, { replace: true })
  }

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null
      if (target?.closest('input, textarea, select')) return
      const at = flat.findIndex((i) => i.id === selected?.id)
      if (event.key === 'j' && at < flat.length - 1) select(flat[at + 1].id)
      if (event.key === 'k' && at > 0) select(flat[at - 1].id)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  return (
    <Page>
      <JunoPageTitle
        title="Inbox"
        subtitle={
          needsYou === 0
            ? 'Nothing needs you right now.'
            : `${needsYou} ${needsYou === 1 ? 'thing needs' : 'things need'} you. Your agents carry on by themselves once you've done your part.`
        }
      />
      {errand && (
        <p className="mb-4 text-[14px] text-ink-3">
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
      {inbox.isSuccess && flat.length === 0 ? (
        <div className="flex items-center gap-3 rounded-[14px] border border-line bg-card p-6">
          <CheckCircle2 className="size-5 text-done-ink" />
          <p className="text-[14px] text-ink-2">
            Nothing needs you right now. Asks from your agents show up here.
          </p>
        </div>
      ) : (
        <div className="grid items-start gap-5 lg:grid-cols-[340px_1fr]">
          <nav
            aria-label="Asks"
            className="overflow-hidden rounded-[14px] border border-line bg-card"
          >
            {order.map((lane) =>
              lanes[lane].length === 0 ? null : (
                <LaneList
                  key={lane}
                  lane={lane}
                  items={lanes[lane]}
                  selectedId={selected?.id}
                  onSelect={select}
                />
              ),
            )}
          </nav>
          {selected && (
            <ItemCard key={selected.id} item={selected} detail focused />
          )}
        </div>
      )}
    </Page>
  )
}

const LANE_STATE: Record<Lane, JunoState> = {
  do: 'needs-you',
  approve: 'needs-you',
  answer: 'needs-you',
  updates: 'done',
}

function LaneList({
  lane,
  items,
  selectedId,
  onSelect,
}: {
  lane: Lane
  items: AllowItem[]
  selectedId?: string
  onSelect: (id: string) => void
}) {
  const batch = useDecideBatch()
  const label = LANES.find((l) => l.lane === lane)?.label ?? lane
  // Only approvals that may be decided together: never payments or submissions.
  const batchable =
    lane === 'approve' &&
    items.length > 1 &&
    items.every((i) => i.rememberOptions.length > 1)
  return (
    <section
      aria-label={label}
      className="border-line border-b last:border-b-0"
    >
      <header className="flex items-center gap-2 px-4 pt-3 pb-1.5">
        <SectionLabel>{label}</SectionLabel>
        <span className="text-[12px] text-ink-3 tabular-nums">
          {items.length}
        </span>
        <span className="flex-1" />
        {batchable && (
          <button
            type="button"
            className="text-[12.5px] text-violet-ink underline-offset-4 hover:underline"
            onClick={() =>
              batch.mutate({
                ids: items.map((i) => i.id),
                decision: { action: 'approve', remember: 'once' },
              })
            }
          >
            Approve all {items.length}
          </button>
        )}
        {lane === 'updates' && (
          <button
            type="button"
            className="text-[12.5px] text-ink-3 underline-offset-4 hover:underline"
            onClick={() =>
              batch.mutate({
                ids: items.map((i) => i.id),
                decision: { action: 'done' },
              })
            }
          >
            Mark all seen
          </button>
        )}
      </header>
      <ul className="pb-1.5">
        {items.map((item) => (
          <li key={item.id}>
            <button
              type="button"
              aria-current={item.id === selectedId ? 'true' : undefined}
              onClick={() => onSelect(item.id)}
              className={cn(
                'flex w-full items-start gap-2.5 px-4 py-2.5 text-left outline-none hover:bg-paper focus-visible:ring-2 focus-visible:ring-violet focus-visible:ring-inset',
                item.id === selectedId && 'bg-violet-tint hover:bg-violet-tint',
                item.state === 'later' && 'opacity-70',
              )}
            >
              <span className="mt-1.5">
                <StateDot state={LANE_STATE[lane]} />
              </span>
              <span className="min-w-0">
                <span className="block font-medium text-[14px] text-ink leading-snug">
                  {item.headline}
                </span>
                <span className="mt-0.5 block truncate text-[12.5px] text-ink-3">
                  {agentNames(item.agents)} · {ago(item.createdMs)}
                  {item.site ? ` · ${item.site}` : ''}
                </span>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  )
}

/** The last few things the agent did before it asked, oldest first. */
function HowItGotHere({ item }: { item: AllowItem }) {
  const steps = useSteps(item.errand, item.sessions[0])
  const recent = (steps.data?.steps ?? [])
    .filter((step) => step.atMs <= item.createdMs + 2000)
    .sort((a, b) => a.atMs - b.atMs)
    .slice(-5)
  if (recent.length === 0) return null
  return (
    <div className="mt-5">
      <SectionLabel className="mb-2">How it got here</SectionLabel>
      <ol className="flex flex-wrap items-center gap-1.5 text-[13px]">
        {recent.map((step, index) => (
          <li key={step.id} className="flex items-center gap-1.5">
            {index > 0 && (
              <ChevronRight aria-hidden className="size-3.5 text-ink-3" />
            )}
            <span className="rounded-full bg-paper px-2.5 py-1 text-ink-2">
              {sentence(step.step || step.why || step.action)}
            </span>
          </li>
        ))}
      </ol>
    </div>
  )
}

/** One item, with one main button. Shared with Home's needs-you strip and the errand page. */
export function ItemCard({
  item,
  focused = false,
  compact = false,
  detail = false,
}: {
  item: AllowItem
  focused?: boolean
  compact?: boolean
  /** The Inbox's right-hand pane: big headline, the exact button, fact tiles, how it got here. */
  detail?: boolean
}) {
  const navigate = useNavigate()
  const shortcut = askShortcut(item)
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
    if (shortcut) {
      navigate(shortcut.to)
      return
    }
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

  const facts = detail ? item.values.slice(0, 3) : []
  const rest = detail ? item.values.slice(3) : item.values
  return (
    <article
      className={cn(
        'rounded-[14px] border border-line bg-card',
        detail ? 'p-6' : 'p-4',
        focused && !detail && 'ring-2 ring-violet/40',
        item.state === 'later' && 'opacity-70',
        isUpdate && !detail && 'bg-paper',
      )}
    >
      {detail && (
        <StatePill state={isUpdate ? 'done' : 'needs-you'}>
          {isUpdate ? 'Update' : LANES.find((l) => l.lane === item.lane)?.label}
        </StatePill>
      )}
      <div className={cn('flex flex-wrap items-start gap-3', detail && 'mt-3')}>
        <div className="min-w-0 flex-1">
          <h3
            className={cn(
              'font-semibold text-ink',
              detail ? 'text-[22px] tracking-[-0.01em]' : 'text-[15px]',
            )}
          >
            {item.headline}
          </h3>
          <p
            className={cn(
              'mt-1 text-ink-3',
              detail ? 'text-[14px]' : 'text-[12.5px]',
            )}
          >
            {agentNames(item.agents)}
            {item.waitingCount > 1 && ` · ${item.waitingCount} waiting on this`}
            {' · '}
            {ago(item.createdMs)}
            {item.site && ` · ${item.site}`}
          </p>
          {!compact && item.detail && (
            <p className="mt-3 text-[14.5px] text-ink-2">{item.detail}</p>
          )}
          {!detail && item.target?.name && item.kind === 'approve' && (
            <p className="mt-1 text-[12.5px] text-ink-3">
              On the page: the "{item.target.name}" {item.target.role ?? ''}
            </p>
          )}
        </div>
        {item.url && (
          <a
            href={item.url}
            target="_blank"
            rel="noreferrer"
            className="text-ink-3 hover:text-ink"
            aria-label="Open the page"
          >
            <ExternalLink className="size-4" />
          </a>
        )}
      </div>
      {detail && item.target?.name && (
        <div className="mt-5 rounded-[12px] bg-paper p-4">
          <SectionLabel className="mb-2.5">
            The exact button the agent will press
          </SectionLabel>
          <span className="inline-flex items-center gap-2 rounded-[8px] border-2 border-amber border-dashed bg-card px-4 py-2 font-semibold text-[14.5px] text-ink">
            <Lock aria-hidden className="size-4 text-amber" />
            {item.target.name}
          </span>
          <p className="mt-2 text-[13px] text-ink-3">
            Locked until you approve. Show me rings it in the tab.
          </p>
        </div>
      )}
      {facts.length > 0 && (
        <div className="mt-4 grid gap-3 sm:grid-cols-3">
          {facts.map((v) => (
            <div
              key={`${v.label}-${v.value}`}
              className="rounded-[12px] border border-line p-3.5"
            >
              <p className="text-[12.5px] text-ink-3">{v.label}</p>
              <p className="mt-1 whitespace-pre-wrap break-words font-semibold text-[16px] text-ink">
                {v.value}
              </p>
            </div>
          ))}
        </div>
      )}
      {!compact && rest.length > 0 && (
        <dl className="mt-3 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 rounded-[10px] bg-paper p-3 text-[14px]">
          {rest.map((v) => (
            <div key={`${v.label}-${v.value}`} className="contents">
              <dt className="text-ink-3">{v.label}</dt>
              <dd className="whitespace-pre-wrap break-words">{v.value}</dd>
            </div>
          ))}
        </dl>
      )}
      {detail && <HowItGotHere item={item} />}
      {item.cannotUndo && (
        <p className="mt-3 font-medium text-[13px] text-stop">
          {item.cannotUndo}
        </p>
      )}
      {item.kind === 'answer' && !shortcut && (
        <Input
          className="mt-3"
          value={answer}
          onChange={(e) => setAnswer(e.target.value)}
          placeholder="Your answer (saved, so you're only asked once)"
        />
      )}
      <div
        className={cn(
          'flex flex-wrap items-center gap-2',
          detail ? 'mt-6' : 'mt-3',
        )}
      >
        <Button
          variant={isUpdate ? 'outline' : 'default'}
          onClick={() => void main()}
          disabled={decide.isPending}
        >
          {handsOn && !shortcut && <Crosshair />}
          {shortcut ? shortcut.label : handsOn ? 'Show me' : item.mainAction}
        </Button>
        {!handsOn && !isUpdate && canShow && !shortcut && (
          <Button
            variant="outline"
            onClick={() => void showMe()}
            disabled={show.isPending}
          >
            <Crosshair /> Show me
          </Button>
        )}
        {item.rememberOptions.length > 1 && !isUpdate && !shortcut && (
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
        {handsOn && item.kind !== 'access' && !shortcut && (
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
