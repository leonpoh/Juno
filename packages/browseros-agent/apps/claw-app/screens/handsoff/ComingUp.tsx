/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Coming up: Juno's calendar, on Home. Agents' holds land here only after the person approved
 * them in the inbox; the person can block out busy time (agents see it only as "Busy"), save any
 * event to their own calendar app as an .ics file, and remove anything.
 */

import {
  CalendarClock,
  CalendarPlus,
  Clock,
  Download,
  Flag,
  Mail,
  Trash2,
} from 'lucide-react'
import { type FormEvent, useState } from 'react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import {
  downloadCalendarFile,
  useAddCalendarEvent,
  useCalendar,
  useRemoveCalendarEvent,
} from '@/modules/handsoff/handsoff.api'
import type {
  CalendarEvent,
  CalendarKind,
} from '@/modules/handsoff/handsoff.types'

const ICONS: Record<CalendarKind, typeof Clock> = {
  interview: CalendarClock,
  deadline: Flag,
  followUp: Mail,
  busy: Clock,
  other: CalendarClock,
}

/** `2026-12-16` + `10:00` as an ISO time in this computer's offset. */
function isoAt(date: string, time: string) {
  const local = new Date(`${date}T${time}:00`)
  const offset = -local.getTimezoneOffset()
  const sign = offset >= 0 ? '+' : '-'
  const pad = (value: number) => String(Math.abs(value)).padStart(2, '0')
  return `${date}T${time}:00${sign}${pad(Math.trunc(offset / 60))}:${pad(offset % 60)}`
}

function EventRow({ event }: { event: CalendarEvent }) {
  const remove = useRemoveCalendarEvent()
  const Icon = ICONS[event.kind] ?? CalendarClock
  const who = event.agent ? `held by ${event.agent}` : 'added by you'
  return (
    <li className="flex flex-wrap items-center gap-3 p-3">
      <Icon className="size-4 shrink-0 text-muted-foreground" />
      <div className="min-w-0 flex-1">
        <p className="font-medium">{event.title}</p>
        <p className="text-muted-foreground text-sm">
          {event.when}
          {event.place ? ` · ${event.place}` : ''} · {who}
        </p>
      </div>
      <Button
        size="sm"
        variant="outline"
        onClick={() => void downloadCalendarFile(event)}
        title="Save as an .ics file for your own calendar app"
      >
        <Download className="size-4" /> Add to my calendar
      </Button>
      <Button
        size="sm"
        variant="ghost"
        disabled={remove.isPending}
        onClick={() => remove.mutate(event.id)}
        aria-label={`Remove ${event.title}`}
      >
        <Trash2 className="size-4" />
      </Button>
    </li>
  )
}

function BlockTime({ onDone }: { onDone: () => void }) {
  const add = useAddCalendarEvent()
  const today = new Date().toISOString().slice(0, 10)
  const [title, setTitle] = useState('Busy')
  const [date, setDate] = useState(today)
  const [from, setFrom] = useState('09:00')
  const [to, setTo] = useState('10:00')
  const submit = (formEvent: FormEvent) => {
    formEvent.preventDefault()
    add.mutate(
      {
        title,
        kind: 'busy',
        start: isoAt(date, from),
        end: isoAt(date, to),
      },
      { onSuccess: onDone },
    )
  }
  return (
    <form
      onSubmit={submit}
      className="flex flex-wrap items-end gap-2 border-t p-3"
      aria-label="Block out time"
    >
      <Input
        aria-label="What"
        className="w-40"
        value={title}
        onChange={(e) => setTitle(e.target.value)}
      />
      <Input
        aria-label="Day"
        type="date"
        className="w-40"
        value={date}
        onChange={(e) => setDate(e.target.value)}
      />
      <Input
        aria-label="From"
        type="time"
        className="w-28"
        value={from}
        onChange={(e) => setFrom(e.target.value)}
      />
      <Input
        aria-label="To"
        type="time"
        className="w-28"
        value={to}
        onChange={(e) => setTo(e.target.value)}
      />
      <Button size="sm" type="submit" disabled={add.isPending}>
        Block it out
      </Button>
      {add.error && (
        <p className="w-full text-destructive text-sm">{add.error.message}</p>
      )}
    </form>
  )
}

export function ComingUp() {
  const calendar = useCalendar()
  const [blocking, setBlocking] = useState(false)
  const events = calendar.data?.events ?? []
  return (
    <section aria-label="Coming up" className="mt-8">
      <div className="flex items-center justify-between gap-2">
        <h2 className="font-semibold text-muted-foreground text-sm">
          Coming up
        </h2>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => setBlocking((open) => !open)}
        >
          <CalendarPlus className="size-4" /> Block out time
        </Button>
      </div>
      <p className="mb-2 text-muted-foreground text-sm">
        Agents ask before holding a time, and see your own plans only as Busy.
        Juno reminds you an hour before, or a day before a deadline.
      </p>
      <div className="rounded-xl border bg-card">
        {events.length === 0 ? (
          <p className="p-3 text-muted-foreground text-sm">
            Nothing yet. Interviews and deadlines appear here once you approve
            them.
          </p>
        ) : (
          <ul className="divide-y">
            {events.slice(0, 8).map((event) => (
              <EventRow key={event.id} event={event} />
            ))}
          </ul>
        )}
        {blocking && <BlockTime onDone={() => setBlocking(false)} />}
      </div>
    </section>
  )
}
