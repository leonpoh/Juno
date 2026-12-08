/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Wire types for Juno's hands-off API (`/api/v1/handsoff/*` on claw-server). They mirror
 * `services/handsoff` in Rust; the server is the source of truth for wording.
 */

export type ItemKind =
  | 'approve'
  | 'check'
  | 'sign_in'
  | 'permission'
  | 'answer'
  | 'access'
  | 'other'

export type ItemState = 'pending' | 'approved' | 'declined' | 'done' | 'later'
export type Remember = 'once' | 'errand' | 'site' | 'always'

export interface LabelledValue {
  label: string
  value: string
}

export interface AllowItem {
  id: string
  kind: ItemKind
  headline: string
  detail?: string
  values: LabelledValue[]
  cannotUndo?: string
  site?: string
  errand?: string
  agents: string[]
  sessions: string[]
  waitingCount: number
  page?: number
  browserTabId?: number
  url?: string
  title?: string
  rememberOptions: Remember[]
  mainAction: string
  createdMs: number
  expiresMs: number
  state: ItemState
}

export interface ItemGroup {
  kind: ItemKind
  count: number
  summary: string
  batchable: boolean
  items: AllowItem[]
}

export interface AllowInbox {
  needsYou: number
  groups: ItemGroup[]
}

export type DecisionAction = 'approve' | 'decline' | 'done' | 'later'

export interface ItemDecision {
  action: DecisionAction
  remember?: Remember
  answer?: string
}

export type ErrandStatus =
  | 'needs_you'
  | 'working'
  | 'parked'
  | 'stopped'
  | 'done'

export interface AgentStatus {
  session: string
  agent: string
  goal: string
  step: string
  progress?: { done: number; total: number } | null
  blocker?: { kind: string; site?: string; whatIsWaiting?: string }
  nextAsk?: string
  sites: string[]
  updatedMs: number
  timeline: { atMs: number; step: string }[]
}

export interface ErrandCard {
  id: string
  goal: string
  createdMs: number
  updatedMs: number
  agents: AgentStatus[]
  budget: { maxActions: number; maxMinutes: number; maxAsksPerDay: number }
  actionsUsed: number
  paused: boolean
  stoppedReason?: string
  doneSummary?: string
  proof: LabelledValue[]
  status: ErrandStatus
  statusLabel: string
  line: string
  needsYou: number
  minutesUsed: number
}

export interface Claim {
  key: string
  label: string
  errand?: string
  agent: string
  claimedMs: number
}

export interface Mission {
  needsYou: number
  errands: ErrandCard[]
  claims: Claim[]
}

export type Effect = 'allow' | 'ask' | 'never'
export type Scope =
  | { type: 'all' }
  | { type: 'site'; site: string }
  | { type: 'errand'; errand: string }

export interface Rule {
  id: string
  scope: Scope
  /** An action kind such as `submit`, or `any`. */
  action: string
  effect: Effect
  label: string
  source: 'default' | 'person' | 'remembered'
  createdMs: number
  expiresMs?: number
}

export interface RuleKind {
  kind: string
  label: string
  irreversible: boolean
}

export interface AuditRecord {
  atMs: number
  event: string
  action: string
  site?: string
  agent?: string
  errand?: string
  rule?: string
  decidedBy: string
  item?: string
}

export type Sharing = 'free' | 'per_site' | 'ask' | 'never'

export interface Job {
  company: string
  title: string
  start: string
  end: string
  location: string
  summary: string
  achievements: string[]
}

export interface Education {
  school: string
  qualification: string
  field: string
  start: string
  end: string
}

export interface Vault {
  profile: {
    fields: Record<string, string>
    workHistory: Job[]
    education: Education[]
    skills: string[]
    cvs: { name: string; path: string; text: string }[]
  }
  scopes: Record<string, Sharing>
  answers: Record<
    string,
    { question: string; answer: string; createdMs: number; used: number }
  >
  siteGrants: string[]
}
