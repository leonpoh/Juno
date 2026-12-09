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
  | 'update'

/** The four lanes of the one Inbox. Every kind belongs to exactly one. */
export type Lane = 'approve' | 'do' | 'answer' | 'updates'

/** The exact control in the live tab an item is about, for Show me. */
export interface ItemTarget {
  role?: string
  name?: string
  node?: number
  css?: string
  hint?: string
}

export type ItemState = 'pending' | 'approved' | 'declined' | 'done' | 'later'
export type Remember = 'once' | 'errand' | 'site' | 'agent' | 'always'

export interface LabelledValue {
  label: string
  value: string
}

export interface AllowItem {
  id: string
  kind: ItemKind
  lane: Lane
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
  target?: ItemTarget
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
  | { type: 'agent'; agent: string }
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
  /** Where each field's value came from, when an agent saved it. */
  sources?: Record<string, VaultSource>
  /** What agents saved lately, newest first, until the person keeps or undoes it. */
  recent?: Learned[]
}

export interface VaultSource {
  agent: string
  from: string
  site?: string | null
  atMs: number
}

export interface Learned {
  id: string
  field: string
  label: string
  value: string
  previous?: string | null
  source: VaultSource
}

export type AccountStatus =
  | 'creating'
  | 'active'
  | 'unsubscribed'
  | 'closure_requested'
  | 'closed'
  | 'abandoned'
export type LoginMethod = 'email' | 'google' | 'apple' | 'passkey'
export type AccountRequest =
  | 'unsubscribe'
  | 'cancel_subscription'
  | 'delete_account'
  | 'retire_alias'

export interface Account {
  id: string
  site: string
  login: string
  method: LoginMethod
  createdMs: number
  createdBy: string
  why: string
  errand?: string
  shared: string[]
  /** The browser password store's id; the password itself is never sent. */
  passwordRef?: string
  status: AccountStatus
  request?: AccountRequest | null
  history: { atMs: number; note: string }[]
}

export type AliasSetting =
  | { provider: 'auto' }
  | { provider: 'gmail_plus'; base: string }
  | { provider: 'domain'; domain: string }
  | { provider: 'icloud' }
  | { provider: 'none' }

export interface AccountSettings {
  caps: { perDay: number; perSite: number }
  alias: AliasSetting
  siteLimits: Record<string, number>
}

export interface AccountRegistry {
  accounts: Account[]
  settings: AccountSettings
}

export type JobStage =
  | 'proposed'
  | 'shortlisted'
  | 'skipped'
  | 'drafting'
  | 'ready_for_review'
  | 'approved'
  | 'submitted'
  | 'interview'
  | 'closed'

export type AnswerSource = 'profile' | 'answer_bank' | 'drafted'

export interface DraftAnswer {
  question: string
  answer: string
  source: AnswerSource
}

export interface JobDraft {
  cv: string
  cvFile?: string
  coverNote?: string
  answers: DraftAnswer[]
  updatedMs: number
}

export interface PipelineJob {
  key: string
  company: string
  title: string
  location: string
  url: string
  site: string
  source: string
  description: string
  fit: number
  reasons: string[]
  concerns: string[]
  flags: string[]
  aggregator: boolean
  salary?: string
  stage: JobStage
  agent: string
  errand?: string
  createdMs: number
  updatedMs: number
  draft?: JobDraft
  submitted?: {
    atMs: number
    confirmation?: string
    url?: string
    draft: JobDraft
    pageValues: LabelledValue[]
  }
  history: { atMs: number; note: string }[]
  item?: string
}

export interface Pipeline {
  jobs: Record<string, PipelineJob>
  pacing: { perDay: number; perEmployer: number }
}

export type JobAction =
  | 'shortlist'
  | 'skip'
  | 'approve'
  | 'request_changes'
  | 'interview'
  | 'closed'

/** One agent on the roster (an MCP client, by the name it reports). */
export interface AgentView {
  name: string
  firstSeenMs: number
  lastSeenMs: number
  paused: boolean
  removed: boolean
  limits: { perDay?: number | null }
  parent?: string
  children: string[]
  /** Metered tokens today, sub-agents included. */
  tokensToday: number
  /** Tokens on a flat subscription today: listed, never limited. */
  unmeteredToday: number
  allowanceToday?: number
  stopped?: string
}

export interface TokenUse {
  atMs: number
  agent: string
  errand?: string
  input: number
  output: number
  model?: string
  metered: boolean
}

export interface AgentsData {
  agents: AgentView[]
  ledger: TokenUse[]
}

export type AgentAction = 'pause' | 'resume' | 'remove' | 'restore' | 'limits'

/** A card in the browser's own card store: metadata only, never the number. */
export interface WalletCard {
  cardId: string
  network: string
  lastFour: string
  expiryMonth: number
  expiryYear: number
  expired: boolean
  name: string
  nickname?: string
  kind: string
}

export interface SpendingLimits {
  currency: string
  /** Minor units (cents). */
  perPayment: number
  perDay: number
  perErrand: number
}

export type PaymentStatus =
  | 'requested'
  | 'approved'
  | 'declined'
  | 'paid'
  | 'expired'
  | 'not_completed'

export interface PaymentRecord {
  id: string
  site: string
  merchant: string
  amount: number
  currency: string
  items: string[]
  cardLabel: string
  agent: string
  errand?: string
  status: PaymentStatus
  createdMs: number
}

export interface Wallet {
  cards: WalletCard[]
  cardsError?: string | null
  limits: SpendingLimits
  payments: PaymentRecord[]
}

export interface NewCard {
  number: string
  expiryMonth: number
  expiryYear: number
  name?: string
}

/** A setting an agent asked to change and the person approved; `undone` once reverted. */
export interface SettingChange {
  id: string
  atMs: number
  agent: string
  setting: string
  from: string
  to: string
  why?: string
  undone: boolean
}

/** A page (or a plain reminder) Juno checks for an agent, without the agent polling. */
export interface Watch {
  id: string
  agent: string
  errand?: string
  what: string
  url?: string
  site?: string
  lookFor?: string
  everyMinutes: number
  nextMs: number
  untilMs?: number
  active: boolean
  lastCheckedMs?: number
  problem?: string
  hits: number
  createdMs: number
}

/** A fact an agent kept for next time (never a secret). */
export interface AgentNote {
  id: string
  agent: string
  text: string
  site?: string
  errand?: string
  createdMs: number
  recalled: number
}

export type CalendarKind =
  | 'interview'
  | 'deadline'
  | 'followUp'
  | 'busy'
  | 'other'

/** An event on Juno's calendar: an agent's approved hold or time the person blocked out. */
export interface CalendarEvent {
  id: string
  title: string
  kind: CalendarKind
  startsMs: number
  endsMs: number
  offsetMinutes: number
  /** Ready to read, in the offset the time was given in. */
  when: string
  place?: string
  /** Missing when the person added it. */
  agent?: string
  errand?: string
  job?: string
  reminded: boolean
  createdMs: number
}

export interface NewCalendarEvent {
  title: string
  kind?: CalendarKind
  start: string
  end: string
  place?: string
}

export type UndoState = 'asked' | 'working' | 'done' | 'failed'

/** The page after an irreversible step, kept by Juno, and how it could be undone. */
export interface Proof {
  id: string
  kind: string
  action: string
  site?: string
  url: string
  title: string
  agent: string
  errand?: string
  approvedBy: string
  atMs: number
  /** Confirmation lines Juno saw afterwards; empty when it saw none. */
  confirmation: string[]
  screenshot?: string
  undo: { how: 'agent' | 'cannot'; text: string }
  undoRequest?: {
    state: UndoState
    askedMs: number
    note?: string
    agent?: string
    outcome?: string
    finishedMs?: number
  }
}

/** A browser profile the person can give an agent or errand: its own cookies and logins. */
export interface AssignedProfile {
  id: string
  name: string
}

export interface BrowserProfiles {
  profiles: { id: string; name: string; directory: string; loaded: boolean }[]
  error?: string | null
  agents: Record<string, AssignedProfile>
  errands: Record<string, AssignedProfile>
}

/** One step an agent took, with the element it touched and its reason (Activity). */
export interface ActivityStep {
  id: string
  atMs: number
  session: string
  agent: string
  errand?: string
  action: string
  element?: { role?: string; name?: string; node?: number; css?: string }
  url?: string
  page?: number
  tabId?: number
  step?: string
  why?: string
  outcome: 'done' | 'waiting' | 'refused'
}
