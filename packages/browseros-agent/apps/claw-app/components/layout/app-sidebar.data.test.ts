import { describe, expect, it } from 'bun:test'
import type { Plan } from '@browseros/claw-api'
import {
  isNavItemActive,
  manageNavItems,
  planTagFor,
  primaryNavItems,
  secondaryNavItemsFor,
} from './app-sidebar.data'
import { pageKeyFor } from './PageTransition'

describe('primaryNavItems', () => {
  it('keeps the daily destinations to Home, Inbox and Activity', () => {
    expect(primaryNavItems.map((item) => item.name)).toEqual([
      'Home',
      'Inbox',
      'Activity',
    ])
  })

  it('puts configuration under Manage and keeps errands such as jobs out of the sidebar', () => {
    expect(manageNavItems.map((item) => item.name)).toEqual([
      'Agents',
      'Connections',
      'Permissions',
      'Spending',
      'Profile & answers',
      'Accounts',
    ])
    const all = [...primaryNavItems, ...manageNavItems].map((item) => item.to)
    expect(all).not.toContain('/jobs')
  })
})

const planOf = (overrides: Partial<Plan> = {}): Plan => ({
  available: true,
  plan: null,
  planName: null,
  features: [],
  status: 'none',
  periodEnd: null,
  endsAt: null,
  graceUntil: null,
  onKey: false,
  checkedAt: null,
  stale: false,
  ...overrides,
})

describe('the ultrafast item', () => {
  const names = (plan?: Plan) =>
    secondaryNavItemsFor(plan).map((item) => item.name)

  it('tests that it sits before Settings, named for Free or ultrafast', () => {
    expect(names(planOf())).toEqual(['Get ultrafast', 'Settings'])
    expect(names(planOf({ status: 'active' }))).toEqual([
      'ultrafast',
      'Settings',
    ])
    expect(secondaryNavItemsFor(planOf())[0]?.to).toBe('/pro')
  })

  it('tests that it stays away without billing, or before the plan is read', () => {
    expect(names(planOf({ available: false }))).toEqual(['Settings'])
    expect(names(undefined)).toEqual(['Settings'])
  })

  it('tests the tag for every status', () => {
    const tag = (status: Plan['status']) =>
      planTagFor(planOf({ status }))?.label ?? null
    expect(tag('none')).toBeNull()
    expect(tag('active')).toBe('On')
    expect(tag('ending')).toBe('Ending')
    expect(tag('paymentFailed')).toBe('Check card')
    expect(tag('unpaid')).toBe('Paused')
    expect(
      planTagFor(planOf({ available: false, status: 'active' })),
    ).toBeNull()
  })

  it('tests that Free offered a trial sees how many days are free, until a plan exists', () => {
    expect(planTagFor(planOf(), 7)).toEqual({
      label: '7 days free',
      status: 'success',
    })
    expect(planTagFor(planOf({ status: 'active' }), 7)?.label).toBe('On')
  })

  it('tests that only a card trial reads Trial; a free trial link reads On', () => {
    const tag = (trialKind: Plan['trialKind']) =>
      planTagFor(planOf({ status: 'active', trial: true, trialKind }))?.label
    expect(tag('card')).toBe('Trial')
    expect(tag('grant')).toBe('On')
    expect(tag(undefined)).toBe('On')
    expect(
      planTagFor(planOf({ status: 'ending', trial: true, trialKind: 'card' }))
        ?.label,
    ).toBe('Ending')
  })
})

describe('isNavItemActive', () => {
  it('matches Home only on the root', () => {
    expect(isNavItemActive('/', '/')).toBe(true)
    expect(isNavItemActive('/', '/audit')).toBe(false)
  })

  it('matches a section and its nested pages, not look-alike paths', () => {
    expect(isNavItemActive('/audit', '/audit')).toBe(true)
    expect(isNavItemActive('/audit', '/audit/session-1/replay')).toBe(true)
    expect(isNavItemActive('/skills', '/skillset')).toBe(false)
  })
})

describe('pageKeyFor', () => {
  it('folds the replay deep link into its task page', () => {
    expect(pageKeyFor('/audit/session-1/replay')).toBe('/audit/session-1')
    expect(pageKeyFor('/audit/session-1')).toBe('/audit/session-1')
    expect(pageKeyFor('/settings')).toBe('/settings')
  })
})
