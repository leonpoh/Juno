/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import type { SessionSummary } from '@browseros/claw-api'
import { ArrowRight, BookmarkPlus } from 'lucide-react'
import { useEffect, useState } from 'react'
import { useNavigate } from 'react-router'
import { FreeMakeSkillDialog } from '@/components/skills/FreeMakeSkillDialog'
import { cn } from '@/lib/utils'
import { AnalyticsEvent, track } from '@/modules/analytics/events'
import {
  canShowMakeSkill,
  type SkillCtaSurface,
} from '@/screens/skill-draft/skill-draft.helpers'

interface MakeSkillButtonProps {
  task: SessionSummary
  /** `row` on Home and History, `page` in the task page header. */
  surface: 'row' | 'page'
  /** Which list a row is in, for analytics; the task page header is always `task_page`. */
  place?: 'home' | 'history'
  /** Rows other than the newest show the button only on hover or focus, from `sm` up. */
  revealOnHover?: boolean
  className?: string
}

/**
 * "Make it a skill" for one finished task. Juno: there are no cloud drafts; a click shows how to
 * have the agent save the task as a skill, and a task that already has one opens it.
 */
export function MakeSkillButton({
  task,
  surface,
  place = 'history',
  revealOnHover = false,
  className,
}: MakeSkillButtonProps) {
  const ctaSurface: SkillCtaSurface = surface === 'page' ? 'task_page' : place
  const navigate = useNavigate()
  const available = canShowMakeSkill(task)
  const saved = task.skillName
  const [open, setOpen] = useState(false)
  const offered = available && !saved
  // Counting an impression is a side effect of the button appearing; no handler runs then.
  useEffect(() => {
    if (offered) countCtaShown(ctaSurface)
  }, [offered, ctaSurface])
  if (!available) return null

  const click = () => {
    if (saved) {
      navigate(`/skills/${encodeURIComponent(saved)}`)
      return
    }
    track(AnalyticsEvent.SkillFromTaskClicked, {
      surface: ctaSurface,
      plan: 'free',
    })
    track(AnalyticsEvent.FreeMakeSkillDialogShown, { surface: ctaSurface })
    setOpen(true)
  }

  return (
    <>
      <button
        type="button"
        onClick={(event) => {
          // Rows sit inside a link to the task page; the button must not follow it.
          event.preventDefault()
          event.stopPropagation()
          click()
        }}
        className={cn(
          'relative inline-flex shrink-0 items-center gap-[7px] whitespace-nowrap rounded-[9px] border border-transparent font-semibold transition-colors focus-visible:outline-2 focus-visible:outline-primary focus-visible:outline-offset-2 active:translate-y-px [&_svg]:size-[15px]',
          surface === 'page'
            ? 'h-[34px] px-3.5 text-[14px]'
            : 'h-[30px] px-3 text-[13.5px]',
          saved
            ? 'border-border bg-card text-primary'
            : 'bg-accent-tint text-accent-ink',
          revealOnHover &&
            !saved &&
            'sm:opacity-0 sm:group-hover:opacity-100 sm:group-focus-within:opacity-100',
          className,
        )}
      >
        {saved ? <ArrowRight aria-hidden /> : <BookmarkPlus aria-hidden />}
        {saved ? 'Open skill' : 'Make it a skill'}
      </button>
      <FreeMakeSkillDialog
        task={task}
        surface={ctaSurface}
        open={open}
        onOpenChange={setOpen}
      />
    </>
  )
}

/** Surfaces whose button has been counted as shown in this app load: one impression each. */
const countedSurfaces = new Set<SkillCtaSurface>()

function countCtaShown(surface: SkillCtaSurface) {
  if (countedSurfaces.has(surface)) return
  countedSurfaces.add(surface)
  track(AnalyticsEvent.SkillFromTaskCtaShown, { surface, plan: 'free' })
}
