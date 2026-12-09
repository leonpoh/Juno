/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Proof and undo, at the top of Activity. After every submit, payment, sign-up or send, Juno
 * keeps the page afterwards: the confirmation it saw (or a warning that it saw none) and a
 * screenshot that stays on this computer. Each proof says how it could be undone; "Undo" asks
 * an agent to do it on the site, and every step of that still comes to the Inbox.
 */

import {
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  Loader2,
  Undo2,
} from 'lucide-react'
import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import {
  useAskUndo,
  useProofScreenshot,
  useProofs,
} from '@/modules/handsoff/handsoff.api'
import { ago } from '@/modules/handsoff/handsoff.helpers'
import type { Proof } from '@/modules/handsoff/handsoff.types'

const UNDO_LABEL = {
  asked: 'Undo asked for; waiting for an agent',
  working: 'An agent is undoing this',
  done: 'Undone',
  failed: "Couldn't be undone",
} as const

function Screenshot({ proof }: { proof: Proof }) {
  const shot = useProofScreenshot(proof)
  if (!proof.screenshot) return null
  if (!shot.data)
    return <div className="h-24 w-36 shrink-0 rounded-md border bg-muted" />
  return (
    <a href={shot.data} target="_blank" rel="noreferrer" className="shrink-0">
      <img
        src={shot.data}
        alt={`The page after: ${proof.title}`}
        className="h-24 w-36 rounded-md border object-cover object-top"
      />
    </a>
  )
}

function UndoControl({ proof }: { proof: Proof }) {
  const ask = useAskUndo()
  const [open, setOpen] = useState(false)
  const [note, setNote] = useState('')
  const request = proof.undoRequest
  if (request) {
    const Icon = request.state === 'working' ? Loader2 : Undo2
    return (
      <p className="flex items-center gap-1.5 text-sm">
        <Icon
          className={`size-4 ${request.state === 'working' ? 'animate-spin' : ''}`}
        />
        {UNDO_LABEL[request.state]}
        {request.agent ? ` (${request.agent})` : ''}
        {request.outcome ? `: ${request.outcome}` : ''}
      </p>
    )
  }
  if (proof.undo.how === 'cannot')
    return <p className="text-muted-foreground text-sm">{proof.undo.text}</p>
  if (!open)
    return (
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="outline" onClick={() => setOpen(true)}>
          <Undo2 className="size-4" /> Undo
        </Button>
        <span className="text-muted-foreground text-sm">{proof.undo.text}</span>
      </div>
    )
  return (
    <form
      className="flex flex-wrap items-center gap-2"
      onSubmit={(event) => {
        event.preventDefault()
        ask.mutate({ id: proof.id, note: note || undefined })
      }}
    >
      <Input
        aria-label="Why (optional)"
        placeholder="Why, for the agent (optional)"
        className="w-72"
        value={note}
        onChange={(event) => setNote(event.target.value)}
      />
      <Button size="sm" type="submit" disabled={ask.isPending}>
        Ask an agent to undo it
      </Button>
      <Button size="sm" variant="ghost" onClick={() => setOpen(false)}>
        Cancel
      </Button>
      {ask.error && (
        <p className="w-full text-destructive text-sm">{ask.error.message}</p>
      )}
    </form>
  )
}

function ProofRow({ proof }: { proof: Proof }) {
  const confirmed = proof.confirmation.length > 0
  return (
    <li className="flex gap-4 p-3">
      <Screenshot proof={proof} />
      <div className="min-w-0 flex-1 space-y-1.5">
        <p className="flex items-start gap-2 font-medium">
          {confirmed ? (
            <CheckCircle2 className="mt-0.5 size-4 shrink-0 text-emerald-600" />
          ) : (
            <AlertTriangle className="mt-0.5 size-4 shrink-0 text-amber-600" />
          )}
          {proof.action}
        </p>
        <p className="text-muted-foreground text-sm">
          {proof.agent} · {ago(proof.atMs)} · let through by {proof.approvedBy}{' '}
          ·{' '}
          <a
            href={proof.url}
            target="_blank"
            rel="noreferrer"
            className="inline-flex items-center gap-1 underline-offset-2 hover:underline"
          >
            page after <ExternalLink className="size-3" />
          </a>
        </p>
        {confirmed ? (
          <blockquote className="border-l-2 pl-2 text-sm">
            {proof.confirmation.map((line) => (
              <p key={line}>{line}</p>
            ))}
          </blockquote>
        ) : (
          <p className="text-amber-700 text-sm dark:text-amber-300">
            Juno saw no confirmation on the page afterwards. Check the
            screenshot before counting this as done.
          </p>
        )}
        <UndoControl proof={proof} />
      </div>
    </li>
  )
}

export function ProofList() {
  const proofs = useProofs()
  const list = proofs.data?.proofs ?? []
  if (list.length === 0) return null
  return (
    <section aria-label="Proof" className="mb-8">
      <h2 className="font-semibold text-muted-foreground text-sm">
        Proof of what was done
      </h2>
      <p className="mb-2 text-muted-foreground text-sm">
        After anything that can't be taken back, Juno keeps the page afterwards.
        Screenshots stay on this computer.
      </p>
      <ul className="divide-y rounded-xl border bg-card">
        {list.slice(0, 20).map((proof) => (
          <ProofRow key={proof.id} proof={proof} />
        ))}
      </ul>
    </section>
  )
}
