/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { skipToken } from '@tanstack/react-query'
import { type ReactNode, useEffect } from 'react'
import { Link, useHref, useLocation } from 'react-router'
import { UltrafastWordmark } from '@/components/audit/UltrafastMarks'
import { useClaudeAuth } from '@/components/chat/ConnectClaude'
import { AgentAvatar, SectionLabel } from '@/components/juno/JunoParts'
import {
  STATE_STYLE,
  sessionState,
  sessionStatusLine,
  taskTitle,
} from '@/components/juno/juno.helpers'
import { AnimatedBadge } from '@/components/motion/animated-badge'
import {
  AnimatedSidebar,
  AnimatedSidebarContent,
  AnimatedSidebarFooter,
  AnimatedSidebarHeader,
  AnimatedSidebarMenu,
  AnimatedSidebarMenuButton,
  AnimatedSidebarMenuItem,
} from '@/components/motion/animated-sidebar'
import { cn } from '@/lib/utils'
import { useCaptureReady } from '@/modules/analytics/capture.hooks'
import {
  AnalyticsEvent,
  track,
  trackOncePerSession,
} from '@/modules/analytics/events'
import { useLiveSessions } from '@/modules/api/audit.hooks'
import { usePlan, usePlanPricing } from '@/modules/api/plan.hooks'
import { useAttentionTitle } from '@/modules/attention/attention.hooks'
import { useAllowInbox } from '@/modules/handsoff/handsoff.api'
import { trialOfferDays } from '@/modules/plan/trial.helpers'
import {
  isNavItemActive,
  manageNavItems,
  type NavItem,
  planTagFor,
  primaryNavItems,
  secondaryNavItemsFor,
} from './app-sidebar.data'

export function SidebarBrand() {
  return (
    <div className="flex items-center gap-2.5 px-1.5">
      <img
        src="/icons/juno.svg"
        alt=""
        aria-hidden
        className="size-[30px] shrink-0 rounded-md"
      />
      <span className="truncate font-extrabold text-[16px] text-cyanotype-ink tracking-[-0.02em]">
        Juno
      </span>
    </div>
  )
}

function NavLinkButton({
  item,
  badge,
  onSelect,
}: {
  item: NavItem
  badge?: ReactNode
  onSelect?: () => void
}) {
  const { pathname } = useLocation()
  const href = useHref(item.to)
  const active = isNavItemActive(item.to, pathname)
  const Icon = item.icon
  return (
    <AnimatedSidebarMenuButton
      href={href}
      isActive={active}
      badge={badge}
      onSelect={onSelect}
      icon={<Icon className="size-4" strokeWidth={2} />}
      className={cn(
        'text-[14.5px] text-ink-2',
        active && 'font-semibold text-violet-ink',
      )}
    >
      {item.name === 'ultrafast' ? <UltrafastWordmark /> : item.name}
    </AnimatedSidebarMenuButton>
  )
}

// beUI's menu clones its direct children to attach the hover pill, so each
// item must be an AnimatedSidebarMenuItem rendered right here, not wrapped.
function NavMenu({
  items,
  badges = {},
  onSelects = {},
}: {
  items: NavItem[]
  badges?: Record<string, ReactNode>
  onSelects?: Record<string, () => void>
}) {
  return (
    <AnimatedSidebarMenu>
      {items.map((item) => (
        <AnimatedSidebarMenuItem key={item.to}>
          <NavLinkButton
            item={item}
            badge={badges[item.to]}
            onSelect={onSelects[item.to]}
          />
        </AnimatedSidebarMenuItem>
      ))}
    </AnimatedSidebarMenu>
  )
}

/**
 * The one sidebar: brand, the daily destinations with words (not icon-only),
 * and Settings with the connected agents pinned to the bottom.
 */
export function AppSidebar() {
  // Loading or unreachable reads as no billing, so the ultrafast item stays hidden.
  const plan = usePlan()
  // Pricing is read only where a free trial could be offered.
  const pricing = usePlanPricing({
    variables:
      plan.data?.available && plan.data.status === 'none' && !plan.data.onKey
        ? undefined
        : skipToken,
  })
  const trialDays = trialOfferDays(plan.data, pricing.data)
  const capturing = useCaptureReady()
  const tag = planTagFor(plan.data, trialDays)

  // Reports what was on screen, which only the rendered sidebar knows; re-runs
  // when PostHog becomes ready, so an impression before then still goes out.
  useEffect(() => {
    if (trialDays > 0 && capturing) {
      trackOncePerSession(AnalyticsEvent.TrialTagShown, {
        trial_days: trialDays,
      })
    }
  }, [trialDays, capturing])

  return (
    <AnimatedSidebar
      ariaLabel="Sidebar"
      collapsible="none"
      panelClassName="bg-sidebar"
    >
      <AnimatedSidebarHeader className="pt-5 pb-4">
        <SidebarBrand />
      </AnimatedSidebarHeader>
      <AnimatedSidebarContent className="px-3">
        <nav aria-label="Main">
          <NavMenu
            items={primaryNavItems}
            badges={{ '/inbox': <NeedsYouCount /> }}
          />
        </nav>
        <RunningNow />
        <nav aria-label="Manage" className="mt-5">
          <SectionLabel className="mb-1 px-2.5">Manage</SectionLabel>
          <NavMenu items={manageNavItems} />
        </nav>
      </AnimatedSidebarContent>
      <AnimatedSidebarFooter className="gap-1 px-3">
        <nav aria-label="Settings">
          <NavMenu
            items={secondaryNavItemsFor(plan.data)}
            onSelects={{
              '/pro': () =>
                track(AnalyticsEvent.ProNavClicked, {
                  source: 'sidebar',
                  trial_badge: trialDays > 0,
                }),
            }}
            badges={
              tag
                ? {
                    '/pro': (
                      <AnimatedBadge
                        status={tag.status}
                        size="sm"
                        showIcon={false}
                      >
                        {tag.label}
                      </AnimatedBadge>
                    ),
                  }
                : undefined
            }
          />
        </nav>
        <ClaudeStatusCard />
      </AnimatedSidebarFooter>
    </AnimatedSidebar>
  )
}

// ---------------------------------------------------------------------------

/**
 * How many things need the person right now, on Inbox: Juno's Approve, Do and Answer items
 * (never Updates) plus any BrowserOS help request not yet in Juno's inbox.
 */
function NeedsYouCount() {
  // Same query keys as Home and Inbox, so this adds no extra request there.
  const live = useLiveSessions({ refetchInterval: 5000 })
  const inbox = useAllowInbox()
  const count =
    inbox.data?.needsYou ??
    live.data?.items.filter((session) => session.live?.helpRequest).length ??
    0
  useAttentionTitle(count)
  if (count === 0) return null
  return (
    <AnimatedBadge
      status="warning"
      size="sm"
      showIcon={false}
      aria-label={`${count} ${count === 1 ? 'agent needs' : 'agents need'} you`}
    >
      {count}
    </AnimatedBadge>
  )
}

const RUNNING_NOW_LIMIT = 5

/**
 * One row per task an agent is running now: its avatar, its name and a live status line,
 * violet while working, amber when it needs you, grey while waiting. Each opens the task.
 */
function RunningNow() {
  const live = useLiveSessions({ refetchInterval: 5000 })
  const { pathname } = useLocation()
  const sessions = (live.data?.items ?? []).slice(0, RUNNING_NOW_LIMIT)
  if (sessions.length === 0) return null
  return (
    <nav aria-label="Running now" className="mt-5">
      <SectionLabel className="mb-1 px-2.5">Running now</SectionLabel>
      <ul className="flex flex-col gap-0.5">
        {sessions.map((session) => {
          const to = `/audit/${session.sessionId}`
          const state = sessionState(session)
          const active = pathname === to
          return (
            <li key={session.sessionId}>
              <Link
                to={to}
                className={cn(
                  'flex items-start gap-2.5 rounded-[9px] px-2.5 py-2 outline-none hover:bg-violet-tint/60 focus-visible:ring-2 focus-visible:ring-violet',
                  active && 'bg-violet-tint',
                )}
              >
                <AgentAvatar size={20} className="mt-0.5" />
                <span className="min-w-0">
                  <span className="block truncate font-medium text-[14px] text-ink">
                    {taskTitle(session.name, session.taskSummary ?? 'Task')}
                  </span>
                  <span
                    className="block truncate text-[12.5px]"
                    style={{ color: STATE_STYLE[state].text }}
                  >
                    {sessionStatusLine(session)}
                  </span>
                </span>
              </Link>
            </li>
          )
        })}
      </ul>
    </nav>
  )
}

/** Whose Claude does the work: "Claude connected, your Claude plan", or a way to connect it. */
function ClaudeStatusCard() {
  const { auth, reachable } = useClaudeAuth()
  const connected = reachable && auth?.loggedIn
  return (
    <Link
      to="/mcp"
      className="mt-2 flex items-center gap-2.5 rounded-[12px] bg-chrome/70 px-3 py-2.5 outline-none hover:bg-chrome focus-visible:ring-2 focus-visible:ring-violet"
    >
      <AgentAvatar size={22} />
      <span className="min-w-0 leading-tight">
        <span className="block font-medium text-[13.5px] text-ink">
          {connected ? 'Claude connected' : 'Connect Claude'}
        </span>
        <span className="block truncate text-[12px] text-ink-3">
          {connected
            ? auth?.plan
              ? `Your Claude ${auth.plan.charAt(0).toUpperCase()}${auth.plan.slice(1)} plan`
              : 'Your Claude plan'
            : "Juno's chat runs on your own Claude"}
        </span>
      </span>
    </Link>
  )
}
