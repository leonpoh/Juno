/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Watching: the pages and reminders Juno keeps for agents, on Home. Juno checks them itself in
 * background tabs and only tells anyone when something new appears, so the person sees what is
 * being watched, how often, what it found, and can stop any of them.
 */

import { Eye, Pause, Play } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { useWatchChange, useWatches } from '@/modules/handsoff/handsoff.api'
import { ago } from '@/modules/handsoff/handsoff.helpers'
import type { Watch } from '@/modules/handsoff/handsoff.types'

function every(minutes: number) {
  if (minutes % 1440 === 0)
    return minutes === 1440 ? 'daily' : `every ${minutes / 1440} days`
  if (minutes % 60 === 0)
    return minutes === 60 ? 'hourly' : `every ${minutes / 60} h`
  return `every ${minutes} min`
}

function WatchRow({ watch }: { watch: Watch }) {
  const change = useWatchChange()
  const where = watch.site ?? 'reminder'
  const found = watch.hits === 1 ? '1 find' : `${watch.hits} finds`
  return (
    <li className="flex flex-wrap items-center gap-3 p-3">
      <Eye className="size-4 shrink-0 text-muted-foreground" />
      <div className="min-w-0 flex-1">
        <p className="font-medium">{watch.what}</p>
        <p className="text-muted-foreground text-sm">
          {where} · {every(watch.everyMinutes)} · {watch.agent} · {found}
          {watch.lastCheckedMs ? ` · checked ${ago(watch.lastCheckedMs)}` : ''}
        </p>
        {watch.problem && (
          <p className="text-amber-700 text-sm dark:text-amber-300">
            {watch.problem}
          </p>
        )}
      </div>
      <Button
        size="sm"
        variant="outline"
        disabled={change.isPending}
        onClick={() => change.mutate({ id: watch.id, active: !watch.active })}
      >
        {watch.active ? (
          <>
            <Pause className="size-4" /> Stop
          </>
        ) : (
          <>
            <Play className="size-4" /> Restart
          </>
        )}
      </Button>
    </li>
  )
}

export function Watching() {
  const watches = useWatches()
  const list = (watches.data?.watches ?? []).filter(
    (watch) => watch.active || watch.hits > 0,
  )
  if (list.length === 0) return null
  return (
    <section aria-label="Watching" className="mt-8">
      <h2 className="font-semibold text-muted-foreground text-sm">Watching</h2>
      <p className="mb-2 text-muted-foreground text-sm">
        Juno checks these for your agents, without using their tokens, and tells
        you when something new shows up.
      </p>
      <ul className="divide-y rounded-xl border bg-card">
        {list.map((watch) => (
          <WatchRow key={watch.id} watch={watch} />
        ))}
      </ul>
    </section>
  )
}
