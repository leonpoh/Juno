/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import type { Plan } from '@browseros/claw-api'
import {
  Bot,
  History,
  House,
  Inbox,
  KeyRound,
  type LucideIcon,
  Plug,
  Settings,
  ShieldCheck,
  Sparkles,
  UserRound,
  Wallet,
} from 'lucide-react'
import type { AnimatedBadgeStatus } from '@/components/motion/animated-badge'
import { isCardTrial } from '@/modules/plan/trial.helpers'

export interface NavItem {
  name: string
  to: string
  icon: LucideIcon
}

/**
 * Daily destinations: what is happening (Home), what needs you (Inbox), what happened
 * (Activity). Errands such as a job search open from Home, not from the sidebar.
 */
export const primaryNavItems: NavItem[] = [
  { name: 'Home', to: '/', icon: House },
  { name: 'Inbox', to: '/inbox', icon: Inbox },
  { name: 'Activity', to: '/audit', icon: History },
]

/** Configuration, grouped under "Manage": who acts, what they reach, what they may do. */
export const manageNavItems: NavItem[] = [
  { name: 'Agents', to: '/agents', icon: Bot },
  { name: 'Connections', to: '/mcp', icon: Plug },
  { name: 'Permissions', to: '/permissions', icon: ShieldCheck },
  { name: 'Spending', to: '/spending', icon: Wallet },
  { name: 'Profile & answers', to: '/profile', icon: UserRound },
  { name: 'Accounts', to: '/accounts', icon: KeyRound },
]

export const secondaryNavItems: NavItem[] = [
  { name: 'Settings', to: '/settings', icon: Settings },
]

/** The ultrafast item goes before Settings, only on builds that sell Pro. */
export function secondaryNavItemsFor(plan: Plan | undefined): NavItem[] {
  if (!plan?.available) return secondaryNavItems
  const name = plan.status === 'none' ? 'Get ultrafast' : 'ultrafast'
  return [{ name, to: '/pro', icon: Sparkles }, ...secondaryNavItems]
}

export interface PlanTag {
  label: string
  status: AnimatedBadgeStatus
}

/**
 * The small tag beside ultrafast in the sidebar. Free has none, unless this
 * computer is offered a free trial (`trialDays`, from `trialOfferDays`); the
 * tag can't be hidden and gives way to the plan's own once there is one.
 */
export function planTagFor(
  plan: Plan | undefined,
  trialDays = 0,
): PlanTag | null {
  if (!plan?.available) return null
  switch (plan.status) {
    case 'none':
      return trialDays > 0
        ? { label: `${trialDays} days free`, status: 'success' }
        : null
    case 'active':
      return isCardTrial(plan)
        ? { label: 'Trial', status: 'info' }
        : { label: 'On', status: 'success' }
    case 'ending':
      return { label: 'Ending', status: 'warning' }
    case 'paymentFailed':
      return { label: 'Check card', status: 'warning' }
    case 'unpaid':
      return { label: 'Paused', status: 'neutral' }
    default:
      return null
  }
}

export function isNavItemActive(to: string, pathname: string): boolean {
  if (to === '/') return pathname === '/'
  return pathname === to || pathname.startsWith(`${to}/`)
}
