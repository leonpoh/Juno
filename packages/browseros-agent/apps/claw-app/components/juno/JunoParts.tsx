/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Small building blocks of the redesigned Juno screens: the agent avatar, state pills and
 * dots, section labels and the one-list "manage" card.
 */

import type { ReactNode } from 'react'
import { ClaudeCodeMark } from '@/components/harness/harness-marks'
import { cn } from '@/lib/utils'
import { type JunoState, STATE_STYLE } from './juno.helpers'

/** Claude's mark on a tinted circle. Sub-agents get their own tint. */
export function AgentAvatar({
  size = 22,
  tint = '#F6E6DE',
  className,
}: {
  size?: number
  tint?: string
  className?: string
}) {
  return (
    <span
      aria-hidden
      className={cn('grid shrink-0 place-items-center rounded-full', className)}
      style={{ width: size, height: size, background: tint }}
    >
      <ClaudeCodeMark
        className="shrink-0"
        style={{ width: size * 0.6, height: size * 0.6 }}
      />
    </span>
  )
}

export function StateDot({ state }: { state: JunoState }) {
  return (
    <span
      aria-hidden
      className={cn(
        'inline-block size-2 shrink-0 rounded-full',
        state === 'working' && 'animate-pulse-dot',
      )}
      style={{ background: STATE_STYLE[state].dot }}
    />
  )
}

export function StatePill({
  state,
  children,
}: {
  state: JunoState
  children?: ReactNode
}) {
  const style = STATE_STYLE[state]
  return (
    <span
      className="inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 font-medium text-[12.5px]"
      style={{ background: style.pill, color: style.text }}
    >
      <StateDot state={state} />
      {children ?? style.label}
    </span>
  )
}

/** "RUNNING NOW", "MANAGE", "LIVE NOW": 11.5px caps labels. */
export function SectionLabel({
  children,
  className,
}: {
  children: ReactNode
  className?: string
}) {
  return (
    <p
      className={cn(
        'font-semibold text-[11.5px] text-label uppercase tracking-[0.06em]',
        className,
      )}
    >
      {children}
    </p>
  )
}

/** Page title and one-line subtitle, the same on every Juno page. */
export function JunoPageTitle({
  title,
  subtitle,
  actions,
}: {
  title: ReactNode
  subtitle?: ReactNode
  actions?: ReactNode
}) {
  return (
    <header className="mb-6 flex items-start justify-between gap-4">
      <div className="min-w-0">
        <h1 className="font-semibold text-[30px] text-ink tracking-[-0.02em]">
          {title}
        </h1>
        {subtitle ? (
          <p className="mt-1 text-[15px] text-ink-3">{subtitle}</p>
        ) : null}
      </div>
      {actions ? <div className="flex shrink-0 gap-2">{actions}</div> : null}
    </header>
  )
}

/** A white card holding one list, rows split by hairlines. */
export function ListCard({
  children,
  className,
}: {
  children: ReactNode
  className?: string
}) {
  return (
    <div
      className={cn(
        'divide-y divide-line overflow-hidden rounded-[14px] border border-line bg-card',
        className,
      )}
    >
      {children}
    </div>
  )
}
