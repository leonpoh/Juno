/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * The Allow inbox: one queue for everything that needs the person, from every agent. Items are
 * grouped by kind with a one-line summary ("3 sign-ins: workday.com ×2, greenhouse.io"); each
 * has one main button, plus Later and Decline. Approvals and permissions of one kind can be
 * decided together; checks and sign-ins are done one by one, in the live page, because a person
 * has to do them. Keyboard: J and K move, Enter does the main action.
 *
 * Nothing here says "error", "failed" or "blocked": the server words items as what is needed.
 */

import { CheckCircle2, ExternalLink } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import { Link } from 'react-router'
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
} from '@/modules/handsoff/handsoff.api'
import {
  ago,
  batchLabel,
  KIND_LABEL,
} from '@/modules/handsoff/handsoff.helpers'
import type {
  AllowItem,
  ItemDecision,
  Remember,
} from '@/modules/handsoff/handsoff.types'

const REMEMBER_LABEL: Record<Remember, string> = {
  once: 'Just this once',
  errand: 'For this errand',
  site: 'Always on this site',
  always: 'Always',
}

export function AllowInbox() {
  useHandsoffLive()
  const inbox = useAllowInbox()
  const batch = useDecideBatch()
  const groups = inbox.data?.groups ?? []
  const flat = useMemo(() => groups.flatMap((g) => g.items), [groups])
  const [focus, setFocus] = useState(0)

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null
      if (target?.closest('input, textarea')) return
      if (event.key === 'j') setFocus((f) => Math.min(flat.length - 1, f + 1))
      if (event.key === 'k') setFocus((f) => Math.max(0, f - 1))
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [flat.length])

  return (
    <Page>
      <PageHeader
        title="Allow inbox"
        back={{ to: '/', label: 'Mission control' }}
        lede="Everything your agents need from you, in one place. Do your part and they carry on by themselves."
      />
      {inbox.isSuccess && flat.length === 0 && (
        <div className="flex items-center gap-3 rounded-xl border border-dashed p-6">
          <CheckCircle2 className="size-5 text-emerald-600" />
          <p className="text-sm">Nothing needs you right now.</p>
        </div>
      )}
      <div className="grid gap-6">
        {groups.map((group) => (
          <section key={group.kind} aria-label={KIND_LABEL[group.kind]}>
            <header className="mb-2 flex items-center gap-3">
              <h2 className="font-semibold">{KIND_LABEL[group.kind]}</h2>
              <span className="text-muted-foreground text-sm">
                {group.summary}
              </span>
              <span className="flex-1" />
              {group.batchable && group.count > 1 && (
                <Button
                  size="sm"
                  onClick={() =>
                    batch.mutate({
                      ids: group.items.map((i) => i.id),
                      decision: { action: 'approve', remember: 'once' },
                    })
                  }
                >
                  {batchLabel(group.kind, group.count)}
                </Button>
              )}
            </header>
            <div className="grid gap-2">
              {group.items.map((item) => (
                <ItemCard
                  key={item.id}
                  item={item}
                  focused={flat[focus]?.id === item.id}
                />
              ))}
            </div>
          </section>
        ))}
      </div>
    </Page>
  )
}

function ItemCard({ item, focused }: { item: AllowItem; focused: boolean }) {
  const decide = useDecide()
  const [remember, setRemember] = useState<Remember | undefined>(
    item.rememberOptions[0],
  )
  const [answer, setAnswer] = useState('')
  const send = (decision: ItemDecision) =>
    decide.mutate({ id: item.id, decision })
  const handsOn =
    item.kind === 'check' || item.kind === 'sign_in' || item.kind === 'access'

  const main = async () => {
    if (handsOn) {
      // The person does this in the live page; the browser notices when it clears.
      if (item.browserTabId)
        await focusBrowserTab(item.browserTabId).catch(() => {})
      else if (item.url) window.open(item.url, '_blank')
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
        !target?.closest('input, textarea, button')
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
          {item.detail && <p className="mt-2 text-sm">{item.detail}</p>}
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
      {item.values.length > 0 && (
        <dl className="mt-3 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 rounded-lg bg-muted/50 p-3 text-sm">
          {item.values.map((v) => (
            <div key={`${v.label}-${v.value}`} className="contents">
              <dt className="text-muted-foreground">{v.label}</dt>
              <dd className="break-words">{v.value}</dd>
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
        <Button onClick={() => void main()} disabled={decide.isPending}>
          {item.mainAction}
        </Button>
        {item.rememberOptions.length > 1 && (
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
        <Button variant="ghost" onClick={() => send({ action: 'later' })}>
          Later
        </Button>
        {!handsOn && (
          <Button variant="ghost" onClick={() => send({ action: 'decline' })}>
            Decline
          </Button>
        )}
        {item.sessions[0] && !item.id.startsWith('help:') && (
          <Link
            to={`/audit/${encodeURIComponent(item.sessions[0])}`}
            className="ml-auto text-muted-foreground text-xs underline-offset-4 hover:underline"
          >
            What the agent did
          </Link>
        )}
      </div>
    </article>
  )
}
