/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { cn } from '@/lib/utils'
import { STATUS_TONE } from '@/modules/handsoff/handsoff.helpers'
import type { ErrandStatus } from '@/modules/handsoff/handsoff.types'

/** The one status word every agent and errand shows, in its one colour. */
export function StatusPill({
  status,
  label,
}: {
  status: ErrandStatus
  label: string
}) {
  return (
    <span
      className={cn(
        'inline-flex h-6 items-center gap-1.5 rounded-full px-2.5 font-semibold text-xs ring-1 ring-inset',
        STATUS_TONE[status],
      )}
    >
      <span
        aria-hidden
        className={cn(
          'size-1.5 rounded-full bg-current',
          status === 'working' && 'animate-pulse',
        )}
      />
      {label}
    </span>
  )
}
