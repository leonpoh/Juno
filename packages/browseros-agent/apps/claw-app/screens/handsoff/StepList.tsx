/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Why it did that: each step an agent took, in one line, with its reason underneath. Hovering a
 * step rings the element it touched in its tab (without switching tabs); "Show me" brings the
 * tab forward and points at it. Reasons are the agent's own words from its last status report,
 * so a step without one says so instead of guessing.
 */

import { Ban, Check, Clock, Crosshair } from 'lucide-react'
import { useRef, useState } from 'react'
import { Button } from '@/components/ui/button'
import { showStep, useSteps } from '@/modules/handsoff/handsoff.api'
import { ago } from '@/modules/handsoff/handsoff.helpers'
import type { ActivityStep } from '@/modules/handsoff/handsoff.types'

const OUTCOME = {
  done: { icon: Check, label: 'done', tone: 'text-emerald-600' },
  waiting: { icon: Clock, label: 'waited for you', tone: 'text-amber-600' },
  refused: { icon: Ban, label: 'refused', tone: 'text-rose-600' },
} as const

const HOVER_DELAY_MS = 400

function StepRow({ step }: { step: ActivityStep }) {
  const outcome = OUTCOME[step.outcome]
  const Icon = outcome.icon
  const hover = useRef<ReturnType<typeof setTimeout> | null>(null)
  const [note, setNote] = useState<string | null>(null)
  const show = async (activate: boolean) => {
    const result = await showStep(step.id, activate).catch(() => null)
    if (!activate) return
    setNote(
      result?.shown === 'pointed'
        ? null
        : result?.shown === 'tab'
          ? 'The page has moved on, so the element is gone.'
          : 'That tab is closed.',
    )
  }
  return (
    <li
      className="flex items-start gap-3 p-3 hover:bg-muted/40"
      onMouseEnter={() => {
        if (!step.element) return
        hover.current = setTimeout(() => void show(false), HOVER_DELAY_MS)
      }}
      onMouseLeave={() => {
        if (hover.current) clearTimeout(hover.current)
      }}
    >
      <Icon className={`mt-0.5 size-4 shrink-0 ${outcome.tone}`} />
      <div className="min-w-0 flex-1">
        <p className="text-sm">
          <span className="font-medium">{step.agent}</span> · {step.action}
          <span className="text-muted-foreground">
            {' '}
            · {outcome.label} · {ago(step.atMs)}
          </span>
        </p>
        <p className="text-muted-foreground text-sm">
          {step.why ? (
            <>Why: {step.why}</>
          ) : step.step ? (
            <>While: {step.step}</>
          ) : (
            <>No reason given</>
          )}
        </p>
        {note && (
          <p className="text-amber-700 text-xs dark:text-amber-300">{note}</p>
        )}
      </div>
      {step.element && (
        <Button size="sm" variant="ghost" onClick={() => void show(true)}>
          <Crosshair className="size-4" /> Show me
        </Button>
      )}
    </li>
  )
}

export function StepList({
  errand,
  session,
  title = 'Steps, and why',
}: {
  errand?: string
  /** One History task's steps. */
  session?: string
  title?: string
}) {
  const steps = useSteps(errand, session)
  const list = steps.data?.steps ?? []
  if (list.length === 0) return null
  return (
    <section aria-label="Steps" className="mb-8">
      <h2 className="font-semibold text-muted-foreground text-sm">{title}</h2>
      <p className="mb-2 text-muted-foreground text-sm">
        Every step that changed a page, with the agent's reason. Point at one to
        see the element it touched.
      </p>
      <ul className="divide-y rounded-xl border bg-card">
        {list.slice(0, 30).map((step) => (
          <StepRow key={step.id} step={step} />
        ))}
      </ul>
    </section>
  )
}
