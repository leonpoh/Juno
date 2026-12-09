/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Pure rules for "Make it a skill" on a finished task: which tasks show the button. Juno: the
 * one-click drafts BrowserOS wrote in its cloud are removed; the agent saves the skill itself.
 */

import type { SessionSummary } from '@browseros/claw-api'

/** A finished, or stopped but error-free, task with at least two steps and no skill yet can become one. */
export function isDraftable(task: SessionSummary): boolean {
  const ended =
    task.status === 'done' ||
    (task.status === 'cancelled' && task.errorCount === 0)
  return ended && task.dispatchCount >= 2 && !task.skillName
}

/**
 * Whether a task shows "Make it a skill": a draftable task, or one that already has a skill (the
 * button opens it).
 */
export function canShowMakeSkill(task: SessionSummary): boolean {
  return Boolean(task.skillName) || isDraftable(task)
}

/** The newest task in a list that could become a skill: its button is always shown. */
export function newestDraftableId(
  tasks: readonly SessionSummary[],
): string | undefined {
  return tasks.find(isDraftable)?.sessionId
}

/** Where "Make it a skill" was shown, as analytics names it. */
export type SkillCtaSurface = 'home' | 'history' | 'task_page'
