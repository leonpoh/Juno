/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import {
  afterAll,
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  mock,
} from 'bun:test'
import type {
  Plan,
  SessionSummary,
  SkillCreate,
  SkillDraftStatus,
} from '@browseros/claw-api'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { parseHTML } from 'linkedom'
import {
  act,
  cloneElement,
  createContext,
  type ReactElement,
  type ReactNode,
  useContext,
} from 'react'
import type { Root } from 'react-dom/client'
import { MemoryRouter, Route, Routes, useParams } from 'react-router'

const api = await import('@/modules/api/client')
const posthog = await import('@/modules/analytics/posthog')

interface Captured {
  event: string
  properties?: Record<string, unknown>
}
/** Every event this file captured, kept across tests: impressions count once per app load. */
const everCaptured: Captured[] = []
let captured: Captured[]

mock.module('@/modules/analytics/posthog', () => ({
  ...posthog,
  capture: (event: string, properties?: Record<string, unknown>) => {
    everCaptured.push({ event, properties })
    captured.push({ event, properties })
  },
}))

let features: string[]
let available: boolean
let draftReply: SkillDraftStatus
let draftCalls: number
let statusCalls: number
let clipboard: string[]
let created: SkillCreate[]
let deleted: string[]

const ready: SkillDraftStatus = {
  status: 'ready',
  draftId: 'd1',
  expiresAt: 0,
  draft: {
    name: 'flipkart-phones-under-budget',
    title: 'Find phones under a budget on Flipkart',
    description: 'Lists the most popular phones under your budget.',
    site: 'flipkart.com',
    steps: [
      'Open flipkart.com and go to Mobiles.',
      'Set the price filter to a maximum of {budget}.',
    ],
    inputs: [
      {
        name: 'budget',
        label: 'Highest price',
        example: '₹30,000',
        kind: 'number',
      },
    ],
    notes: [],
    effects: 'read',
    confidence: 'high',
  },
}

const plan = (): Plan => ({
  available,
  plan: 'ultrafast',
  planName: 'ultrafast',
  features,
  status: 'active',
  periodEnd: null,
  endsAt: null,
  graceUntil: null,
  onKey: false,
  checkedAt: null,
  stale: false,
})

mock.module('@/modules/api/client', () => ({
  ...api,
  apiClient: async () => ({
    getPlan: async () => plan(),
    getSkillDraft: async () => {
      statusCalls += 1
      return { status: 'none' }
    },
    draftSkillFromSession: async () => {
      draftCalls += 1
      await new Promise((resolve) => setTimeout(resolve, 5))
      return draftReply
    },
    createSkill: async (body: SkillCreate) => {
      created.push(body)
      return {
        name: body.name,
        description: body.description,
        origin: 'history',
        version: 1,
        linkedAgents: [],
        runCount: 0,
        cleanRunCount: 0,
        createdAt: 0,
        updatedAt: 0,
      }
    },
    deleteSkill: async ({ name }: { name: string }) => {
      deleted.push(name)
    },
    listSkills: async () => ({ items: [] }),
    listSessions: async () => ({ items: [] }),
  }),
}))

// The beUI modal animates through motion and measures the DOM, which linkedom cannot do. A plain
// dialog keeps the open state and the views.
mock.module('@/components/motion/morphing-modal', () => ({
  MorphingModal: ({
    viewId,
    children,
  }: {
    viewId: string | null
    children: ReactNode
  }) =>
    viewId ? (
      <div role="dialog" data-view={viewId}>
        {children}
      </div>
    ) : null,
}))
mock.module('@/components/motion/tooltip', () => ({
  Tooltip: ({ children }: { children: ReactNode }) => <>{children}</>,
  TooltipTrigger: ({ children }: { children: ReactNode }) => <>{children}</>,
  TooltipContent: ({ children }: { children: ReactNode }) => (
    <span role="tooltip">{children}</span>
  ),
}))
mock.module('@/components/copy/CopyButton', () => ({
  CopyButton: ({ text, onCopied }: { text: string; onCopied?: () => void }) => (
    <button
      type="button"
      onClick={() => {
        clipboard.push(text)
        onCopied?.()
      }}
    >
      Copy {text}
    </button>
  ),
}))

const ModalOpen = createContext<{
  open: boolean
  setOpen: (open: boolean) => void
}>({ open: false, setOpen: () => undefined })

// The beUI center modal animates and measures the DOM too; a plain dialog keeps its open state.
mock.module('@/components/motion/center-morph-modal', () => ({
  CenterMorphModal: ({
    open,
    onOpenChange,
    children,
  }: {
    open?: boolean
    onOpenChange?: (open: boolean) => void
    children: ReactNode
  }) => (
    <ModalOpen.Provider
      value={{ open: Boolean(open), setOpen: (next) => onOpenChange?.(next) }}
    >
      {children}
    </ModalOpen.Provider>
  ),
  CenterMorphModalContent: ({
    ariaLabel,
    children,
  }: {
    ariaLabel: string
    children: ReactNode
  }) =>
    useContext(ModalOpen).open ? (
      <div role="alertdialog" aria-label={ariaLabel}>
        {children}
      </div>
    ) : null,
  CenterMorphModalClose: ({
    children,
  }: {
    children: ReactElement<{ onClick?: () => void }>
  }) => {
    const modal = useContext(ModalOpen)
    return cloneElement(children, {
      onClick: () => {
        children.props.onClick?.()
        modal.setOpen(false)
      },
    })
  },
}))

const { MakeSkillButton } = await import('./MakeSkillButton')

afterAll(() => mock.restore())

const globalNames = [
  'window',
  'document',
  'navigator',
  'HTMLElement',
  'Node',
  'Event',
  'requestAnimationFrame',
  'cancelAnimationFrame',
  'getComputedStyle',
] as const
const globalDescriptors = new Map(
  globalNames.map((name) => [
    name,
    Object.getOwnPropertyDescriptor(globalThis, name),
  ]),
)

let root: Root
let container: HTMLElement

function define(name: string, value: unknown) {
  Object.defineProperty(globalThis, name, {
    configurable: true,
    writable: true,
    value,
  })
}

function task(overrides: Partial<SessionSummary> = {}): SessionSummary {
  return {
    sessionId: 'f392a113',
    slug: 'claude-code',
    label: 'Claude Code',
    name: 'Browsed www.flipkart.com',
    site: 'www.flipkart.com',
    startedAt: Date.now() - 60_000,
    durationMs: 300_000,
    dispatchCount: 12,
    toolSequence: [],
    status: 'done',
    errorCount: 0,
    ...overrides,
  }
}

beforeEach(async () => {
  features = ['claw.ultrafast']
  available = true
  draftReply = ready
  draftCalls = 0
  statusCalls = 0
  clipboard = []
  created = []
  deleted = []
  captured = []
  const dom = parseHTML(
    '<!doctype html><html><body><div id="root"></div></body></html>',
  )
  define('window', dom.window)
  define('document', dom.document)
  define('navigator', dom.window.navigator)
  define('HTMLElement', dom.window.HTMLElement)
  define('Node', dom.window.Node)
  define('Event', dom.window.Event)
  define('requestAnimationFrame', (run: FrameRequestCallback) =>
    setTimeout(() => run(0), 0),
  )
  define('cancelAnimationFrame', (id: number) => clearTimeout(id))
  define('getComputedStyle', () => ({ getPropertyValue: () => '' }))
  define('IS_REACT_ACT_ENVIRONMENT', true)
  container = dom.document.getElementById('root') as unknown as HTMLElement
  const { createRoot } = await import('react-dom/client')
  root = createRoot(container)
})

afterEach(async () => {
  await act(async () => root.unmount())
  for (const [name, descriptor] of globalDescriptors) {
    if (descriptor) Object.defineProperty(globalThis, name, descriptor)
    else Reflect.deleteProperty(globalThis, name)
  }
  Reflect.deleteProperty(globalThis, 'IS_REACT_ACT_ENVIRONMENT')
})

async function settle(ticks = 6) {
  for (let tick = 0; tick < ticks; tick += 1) {
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 5))
    })
  }
}

async function mount(summary: SessionSummary) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  await act(async () => {
    root.render(
      <QueryClientProvider client={client}>
        <MemoryRouter initialEntries={['/']}>
          <Routes>
            <Route
              path="/"
              element={<MakeSkillButton task={summary} surface="page" />}
            />
            <Route path="/skills" element={<p>Skills page</p>} />
            <Route path="/skills/:name" element={<SkillPage />} />
          </Routes>
        </MemoryRouter>
      </QueryClientProvider>,
    )
  })
  await settle()
}

function SkillPage() {
  const { name } = useParams()
  return <p>Skill page {name}</p>
}

function text(): string {
  return (container.textContent ?? '').replace(/\s+/g, ' ')
}

/** The button whose shown label (the one not hidden from assistive tech) is `label`. */
function button(label: string): HTMLButtonElement | undefined {
  return [...container.querySelectorAll('button')].find((candidate) => {
    const shown = candidate.querySelector('span:not([aria-hidden="true"])')
    return (shown?.textContent ?? candidate.textContent ?? '').trim() === label
  }) as HTMLButtonElement | undefined
}

async function click(target: Element | undefined) {
  if (!target) throw new Error('nothing to click')
  await act(async () => {
    target.dispatchEvent(new Event('click', { bubbles: true }))
  })
}

function dialog(label: string): Element | null {
  return container.querySelector(`[aria-label="${label}"]`)
}

/** A plain button by its visible text, such as one inside a dialog. */
function plainButton(label: string, within: ParentNode = container) {
  return [...within.querySelectorAll('button')].find(
    (candidate) => (candidate.textContent ?? '').trim() === label,
  )
}

describe('making a skill from a task', () => {
  it('tests that a task stopped without errors gets the button', async () => {
    await mount(task({ status: 'cancelled', errorCount: 0 }))
    expect(button('Make it a skill')).toBeDefined()
  })

  it('tests that a task stopped after errors gets no button', async () => {
    await mount(task({ status: 'cancelled', errorCount: 1 }))
    expect(button('Make it a skill')).toBeUndefined()
  })

  it('tests that a task with a skill opens it instead', async () => {
    await mount(task({ skillName: 'neo-flipkart-phones-under-budget' }))
    expect(button('Open skill')).toBeDefined()
  })

})

describe('making a skill on a free plan', () => {
  it('tests that the button shows on a free plan and hands the job to the agent', async () => {
    features = []
    await mount(task())
    await click(button('Make it a skill'))

    const free = dialog('Make this a skill')
    expect(free).not.toBeNull()
    expect(free?.textContent).toContain(
      'Ask Claude Code to save it. Paste this into the chat where it did this task:',
    )
    // Juno: no paid plans, so no upgrade line or link.
    expect(free?.textContent).not.toContain('ultrafast')
    expect(free?.querySelector('a[href="/pro"]')).toBeNull()
    expect(text()).not.toContain('Copied. Now paste it into Claude Code.')

    await click(
      plainButton('Copy save this as a skill in neo', free ?? undefined),
    )
    expect(clipboard).toEqual(['save this as a skill in neo'])
    expect(text()).toContain('Copied. Now paste it into Claude Code.')

    await click(plainButton('Done', free ?? undefined))
    await settle()
    expect(dialog('Make this a skill')).toBeNull()
    expect(draftCalls).toBe(0)
    expect(statusCalls).toBe(0)
    expect(captured).toContainEqual({
      event: 'skill_from_task_clicked',
      properties: { surface: 'task_page', plan: 'free' },
    })
    expect(captured).toContainEqual({
      event: 'free_make_skill_phrase_copied',
      properties: { surface: 'task_page' },
    })
  })

  it('tests that a free plan opens a skill the task already has', async () => {
    features = []
    await mount(task({ skillName: 'neo-flipkart-phones-under-budget' }))
    await click(button('Open skill'))

    expect(text()).toContain('Skill page neo-flipkart-phones-under-budget')
    expect(statusCalls).toBe(0)
  })
})
