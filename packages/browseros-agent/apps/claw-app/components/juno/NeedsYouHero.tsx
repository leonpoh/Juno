/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Home's first card: the one thing that needs you most, in amber, with a picture of the page
 * and one main button. The rest wait in the Inbox.
 */

import { Link, useNavigate } from 'react-router'
import { Button } from '@/components/ui/button'
import { useApiBaseUrl } from '@/modules/api/audit.hooks'
import { focusBrowserTab } from '@/modules/api/focus.hooks'
import {
  useAllowInbox,
  useDecide,
  useShowItem,
} from '@/modules/handsoff/handsoff.api'
import { ago, byLane } from '@/modules/handsoff/handsoff.helpers'
import type { AllowItem } from '@/modules/handsoff/handsoff.types'
import { agentNames, askShortcut } from './juno.helpers'

export function pendingAsks(groups: { items: AllowItem[] }[] | undefined) {
  const items = (groups ?? []).flatMap((g) => g.items)
  const lanes = byLane(items.filter((item) => item.state === 'pending'))
  return [...lanes.do, ...lanes.approve, ...lanes.answer]
}

export function NeedsYouHero() {
  const inbox = useAllowInbox()
  const asks = pendingAsks(inbox.data?.groups)
  const item = asks[0]
  if (!item) return null
  return <Hero item={item} more={asks.length - 1} />
}

function Hero({ item, more }: { item: AllowItem; more: number }) {
  const decide = useDecide()
  const show = useShowItem()
  const navigate = useNavigate()
  const shortcut = askShortcut(item)
  const base = useApiBaseUrl()
  const session = item.sessions[0]
  const handsOn =
    item.kind === 'check' || item.kind === 'sign_in' || item.kind === 'access'
  const showMe = async () => {
    const result = await show.mutateAsync(item.id).catch(() => null)
    if ((!result || result.shown === 'no_tab') && item.browserTabId)
      await focusBrowserTab(item.browserTabId).catch(() => {})
  }
  const main = () => {
    if (shortcut) navigate(shortcut.to)
    else if (handsOn) void showMe()
    else navigate(`/inbox?item=${encodeURIComponent(item.id)}`)
  }
  const label = shortcut?.label ?? (handsOn ? 'Show me' : 'Review')
  return (
    <section
      aria-label="Needs you"
      className="flex gap-5 rounded-[14px] border border-amber-line bg-amber-tint p-4"
    >
      {session && base && (
        <img
          alt=""
          src={`${base}/api/v1/sessions/${encodeURIComponent(session)}/preview`}
          className="hidden aspect-[4/3] w-[220px] shrink-0 rounded-[10px] border border-line bg-card object-cover object-top sm:block"
          onError={(event) => {
            event.currentTarget.style.display = 'none'
          }}
        />
      )}
      <div className="min-w-0 flex-1 py-1">
        <span className="rounded-full bg-amber-pill px-2.5 py-0.5 font-medium text-[12.5px] text-amber-ink">
          Needs you
        </span>
        <h2 className="mt-2 font-semibold text-[19px] text-ink">
          {item.headline}
        </h2>
        <p className="mt-1 text-[14px] text-ink-3">
          {agentNames(item.agents)} · {ago(item.createdMs)}
          {item.site ? ` · ${item.site}` : ''}
          {item.detail ? `. ${item.detail}` : ''}
        </p>
        <div className="mt-4 flex flex-wrap items-center gap-2">
          <Button onClick={main}>{label}</Button>
          <Button
            variant="outline"
            onClick={() =>
              decide.mutate({ id: item.id, decision: { action: 'later' } })
            }
          >
            Later
          </Button>
          {more > 0 && (
            <Link
              to="/inbox"
              className="ml-1 text-[14px] text-violet-ink underline underline-offset-4"
            >
              {more} more in Inbox
            </Link>
          )}
        </div>
      </div>
    </section>
  )
}
