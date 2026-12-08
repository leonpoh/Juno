/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * What agents remember: the notes agents keep for next time ("Acme asks for a cover letter on
 * page 3"), shown on Profile & answers so the person sees what agents know and can delete any
 * note. Notes never hold secrets; the server refuses codes, passwords and card numbers.
 */

import { Trash2 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { useAgentNotes, useForgetNote } from '@/modules/handsoff/handsoff.api'
import { ago } from '@/modules/handsoff/handsoff.helpers'

export function AgentNotes() {
  const notes = useAgentNotes()
  const forget = useForgetNote()
  const list = notes.data?.notes ?? []
  return (
    <section aria-label="What agents remember" className="mt-6">
      <h2 className="font-semibold">What agents remember</h2>
      <p className="mb-2 text-muted-foreground text-sm">
        Facts agents keep so they don't relearn them. Never passwords, codes or
        card numbers.
      </p>
      <ul className="divide-y rounded-xl border">
        {list.length === 0 && (
          <li className="p-4 text-muted-foreground text-sm">
            Nothing yet. Notes appear here as agents work.
          </li>
        )}
        {list.map((note) => (
          <li key={note.id} className="flex items-center gap-3 px-4 py-2">
            <div className="min-w-0 flex-1">
              <p className="text-sm">{note.text}</p>
              <p className="text-muted-foreground text-xs">
                {note.agent}
                {note.site ? ` · ${note.site}` : ''} · {ago(note.createdMs)}
                {note.recalled > 0 ? ` · used ${note.recalled}×` : ''}
              </p>
            </div>
            <Button
              size="sm"
              variant="ghost"
              aria-label="Delete note"
              disabled={forget.isPending}
              onClick={() => forget.mutate(note.id)}
            >
              <Trash2 className="size-4" />
            </Button>
          </li>
        ))}
      </ul>
    </section>
  )
}
