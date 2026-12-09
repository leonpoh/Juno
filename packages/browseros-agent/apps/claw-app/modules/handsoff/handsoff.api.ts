/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Data hooks for Juno's screens. They call claw-server's `/api/v1/handsoff/*` routes on the
 * same base URL the rest of the cockpit uses, and re-read whenever the server's change stream
 * (`/api/v1/handsoff/events`) says the Allow inbox moved, so a held agent's card appears the
 * moment it is held. Mission control also polls every few seconds, because agents' status
 * reports do not go through the inbox.
 */

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'
import { resolveApiBaseUrl } from '@/modules/api/client'
import type {
  AccountRegistry,
  AccountRequest,
  AccountSettings,
  AccountStatus,
  ActivityStep,
  AgentAction,
  AgentNote,
  AgentsData,
  AllowInbox,
  AssignedProfile,
  AuditRecord,
  BrowserProfiles,
  CalendarEvent,
  ItemDecision,
  JobAction,
  Mission,
  NewCalendarEvent,
  NewCard,
  Pipeline,
  Proof,
  Rule,
  RuleKind,
  SettingChange,
  SpendingLimits,
  Vault,
  Wallet,
  Watch,
} from './handsoff.types'

const KEY = ['handsoff'] as const

async function call<T>(path: string, init?: RequestInit): Promise<T> {
  const base = await resolveApiBaseUrl()
  const response = await fetch(`${base}/api/v1/handsoff${path}`, {
    ...init,
    headers: { 'content-type': 'application/json', ...init?.headers },
  })
  if (!response.ok) {
    // The server words its refusals for people ("The browser isn't connected."); show those.
    const body = (await response.json().catch(() => null)) as {
      error?: string
    } | null
    throw new Error(body?.error ?? `Juno API ${path}: ${response.status}`)
  }
  if (response.status === 204) return undefined as T
  return (await response.json()) as T
}

/** Re-reads every hands-off query when the server says the inbox changed. */
export function useHandsoffLive() {
  const client = useQueryClient()
  useEffect(() => {
    let source: EventSource | null = null
    let cancelled = false
    void resolveApiBaseUrl().then((base) => {
      if (cancelled || typeof EventSource === 'undefined') return
      source = new EventSource(`${base}/api/v1/handsoff/events`)
      source.addEventListener('allow', () => {
        void client.invalidateQueries({ queryKey: KEY })
      })
    })
    return () => {
      cancelled = true
      source?.close()
    }
  }, [client])
}

export function useMission() {
  return useQuery({
    queryKey: [...KEY, 'mission'],
    queryFn: () => call<Mission>('/mission'),
    refetchInterval: 4000,
  })
}

export function useAllowInbox() {
  return useQuery({
    queryKey: [...KEY, 'allow'],
    queryFn: () => call<AllowInbox>('/allow'),
    refetchInterval: 5000,
  })
}

export function useRules() {
  return useQuery({
    queryKey: [...KEY, 'rules'],
    queryFn: () => call<{ rules: Rule[]; kinds: RuleKind[] }>('/rules'),
  })
}

export function useConsentAudit(limit = 200) {
  return useQuery({
    queryKey: [...KEY, 'audit', limit],
    queryFn: () => call<{ records: AuditRecord[] }>(`/audit?limit=${limit}`),
  })
}

export function useVault() {
  return useQuery({
    queryKey: [...KEY, 'profile'],
    queryFn: () => call<Vault>('/profile'),
  })
}

function useHandsoffMutation<V>(fn: (vars: V) => Promise<unknown>) {
  const client = useQueryClient()
  return useMutation({
    mutationFn: fn,
    onSettled: () => client.invalidateQueries({ queryKey: KEY }),
  })
}

export function useDecide() {
  return useHandsoffMutation(
    ({ id, decision }: { id: string; decision: ItemDecision }) =>
      call(`/allow/${encodeURIComponent(id)}`, {
        method: 'POST',
        body: JSON.stringify(decision),
      }),
  )
}

export function useDecideBatch() {
  return useHandsoffMutation(
    ({ ids, decision }: { ids: string[]; decision: ItemDecision }) =>
      call('/allow/batch', {
        method: 'POST',
        body: JSON.stringify({ ids, ...decision }),
      }),
  )
}

export function useErrandAction() {
  return useHandsoffMutation(
    (body: {
      id: string
      action: 'pause' | 'resume' | 'stop' | 'remove' | 'redirect' | 'budget'
      redirect?: string
      maxActions?: number
      maxMinutes?: number
    }) =>
      call(`/errands/${encodeURIComponent(body.id)}`, {
        method: 'POST',
        body: JSON.stringify(body),
      }),
  )
}

export function useStopAll() {
  return useHandsoffMutation(() => call('/stop-all', { method: 'POST' }))
}

export function useSaveRule() {
  return useHandsoffMutation((rule: Partial<Rule>) =>
    call('/rules', { method: 'POST', body: JSON.stringify(rule) }),
  )
}

export function useRevokeRule() {
  return useHandsoffMutation((id: string) =>
    call(`/rules/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  )
}

/** What agents noted for next time; the person can delete any note. */
export function useAgentNotes() {
  return useQuery({
    queryKey: [...KEY, 'memory'],
    queryFn: () => call<{ notes: AgentNote[] }>('/memory'),
  })
}

export function useForgetNote() {
  return useHandsoffMutation((id: string) =>
    call(`/memory/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  )
}

/** Pages and reminders Juno keeps for agents. Polled, since watches tick in the background. */
export function useWatches() {
  return useQuery({
    queryKey: [...KEY, 'watches'],
    queryFn: () => call<{ watches: Watch[] }>('/watches'),
    refetchInterval: 30_000,
  })
}

export function useWatchChange() {
  return useHandsoffMutation(
    ({ id, active }: { id: string; active: boolean }) =>
      call(`/watches/${encodeURIComponent(id)}`, {
        method: 'POST',
        body: JSON.stringify({ active }),
      }),
  )
}

/** Steps agents took, newest first; one errand's when given. */
/** Recent steps, or only one errand's or one task's (a History session id). */
export function useSteps(errand?: string, session?: string) {
  return useQuery({
    queryKey: [...KEY, 'steps', errand ?? '', session ?? ''],
    queryFn: () =>
      call<{ steps: ActivityStep[] }>(
        `/steps?limit=60${errand ? `&errand=${encodeURIComponent(errand)}` : ''}${session ? `&session=${encodeURIComponent(session)}` : ''}`,
      ),
    refetchInterval: 5_000,
  })
}

/** Rings a step's element in its tab; `activate` brings the tab forward. */
export function showStep(id: string, activate: boolean) {
  return call<{ shown: 'pointed' | 'tab' | 'no_tab'; error?: string }>(
    `/steps/${encodeURIComponent(id)}/show`,
    { method: 'POST', body: JSON.stringify({ activate }) },
  )
}

/** The browser's profiles, and which agents and errands work in one of their own. */
export function useBrowserProfiles() {
  return useQuery({
    queryKey: [...KEY, 'browser-profiles'],
    queryFn: () => call<BrowserProfiles>('/browser-profiles'),
  })
}

export function useAssignProfile() {
  return useHandsoffMutation(
    (body: {
      agent?: string
      errand?: string
      profile: AssignedProfile | null
    }) =>
      call('/browser-profiles', { method: 'POST', body: JSON.stringify(body) }),
  )
}

/** Proof of every irreversible step, newest first. */
export function useProofs() {
  return useQuery({
    queryKey: [...KEY, 'proofs'],
    queryFn: () => call<{ proofs: Proof[] }>('/proofs'),
    refetchInterval: 15_000,
  })
}

/** A proof's screenshot as an object URL. Fetched, since Juno's API answers only Juno's pages. */
export function useProofScreenshot(proof: Proof) {
  return useQuery({
    queryKey: [...KEY, 'proof-screenshot', proof.id],
    enabled: Boolean(proof.screenshot),
    staleTime: Number.POSITIVE_INFINITY,
    queryFn: async () => {
      const base = await resolveApiBaseUrl()
      const response = await fetch(
        `${base}/api/v1/handsoff/proofs/${encodeURIComponent(proof.id)}/screenshot`,
      )
      if (!response.ok) return null
      return URL.createObjectURL(await response.blob())
    },
  })
}

export function useAskUndo() {
  return useHandsoffMutation(({ id, note }: { id: string; note?: string }) =>
    call(`/proofs/${encodeURIComponent(id)}/undo`, {
      method: 'POST',
      body: JSON.stringify({ note }),
    }),
  )
}

/** What's coming up on Juno's calendar. Polled, so a reminder's "reminded" mark keeps up. */
export function useCalendar() {
  return useQuery({
    queryKey: [...KEY, 'calendar'],
    queryFn: () => call<{ events: CalendarEvent[] }>('/calendar'),
    refetchInterval: 60_000,
  })
}

export function useAddCalendarEvent() {
  return useHandsoffMutation((event: NewCalendarEvent) =>
    call('/calendar', { method: 'POST', body: JSON.stringify(event) }),
  )
}

export function useRemoveCalendarEvent() {
  return useHandsoffMutation((id: string) =>
    call(`/calendar/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  )
}

/**
 * Saves an event as an .ics file for the person's own calendar app. Fetched rather than linked,
 * because Juno's API answers only Juno's own pages.
 */
export async function downloadCalendarFile(event: CalendarEvent) {
  const base = await resolveApiBaseUrl()
  const response = await fetch(
    `${base}/api/v1/handsoff/calendar/${encodeURIComponent(event.id)}/ics`,
  )
  if (!response.ok) throw new Error(`Juno API calendar: ${response.status}`)
  const url = URL.createObjectURL(await response.blob())
  const link = document.createElement('a')
  link.href = url
  link.download = `${event.title.replace(/[^\w -]/g, '').trim() || 'event'}.ics`
  link.click()
  URL.revokeObjectURL(url)
}

/** Settings agents changed with the person's approval, newest first, each undoable. */
export function useSettingChanges() {
  return useQuery({
    queryKey: [...KEY, 'settings-changes'],
    queryFn: () => call<{ changes: SettingChange[] }>('/settings/changes'),
  })
}

export function useUndoSetting() {
  return useHandsoffMutation((id: string) =>
    call(`/settings/${encodeURIComponent(id)}/undo`, { method: 'POST' }),
  )
}

export function useSaveVault() {
  return useHandsoffMutation((vault: Vault) =>
    call('/profile', { method: 'PUT', body: JSON.stringify(vault) }),
  )
}

/** Keep or undo something an agent saved to the Vault. */
export function useLearnedAction() {
  return useHandsoffMutation((body: { id: string; action: 'keep' | 'undo' }) =>
    call(`/profile/learned/${encodeURIComponent(body.id)}`, {
      method: 'POST',
      body: JSON.stringify({ action: body.action }),
    }),
  )
}

export function useAccounts() {
  return useQuery({
    queryKey: [...KEY, 'accounts'],
    queryFn: () => call<AccountRegistry>('/accounts'),
    refetchInterval: 10000,
  })
}

/** Ask an agent to clean up an account, withdraw that ask (`request: null`), or set its status. */
export function useChangeAccount() {
  return useHandsoffMutation(
    ({
      id,
      ...body
    }: {
      id: string
      request?: AccountRequest | null
      status?: AccountStatus
    }) =>
      call(`/accounts/${encodeURIComponent(id)}`, {
        method: 'POST',
        body: JSON.stringify(body),
      }),
  )
}

export function useSaveAccountSettings() {
  return useHandsoffMutation((settings: AccountSettings) =>
    call('/accounts/settings', {
      method: 'PUT',
      body: JSON.stringify(settings),
    }),
  )
}

export function useJobs() {
  return useQuery({
    queryKey: [...KEY, 'jobs'],
    queryFn: () => call<Pipeline>('/jobs'),
    refetchInterval: 5000,
  })
}

/** The person's decision on one job: shortlist or skip it, approve its review card or ask for changes. */
export function useJobAction() {
  return useHandsoffMutation(
    ({
      jobKey,
      action,
      note,
    }: {
      jobKey: string
      action: JobAction
      note?: string
    }) =>
      call(`/jobs/${encodeURIComponent(jobKey)}`, {
        method: 'POST',
        body: JSON.stringify({ action, note }),
      }),
  )
}

/** "Show me": brings the item's tab forward and points at the exact control. Never decides. */
export function useShowItem() {
  return useMutation({
    mutationFn: (id: string) =>
      call<{ shown: 'pointed' | 'tab' | 'no_tab' }>(
        `/allow/${encodeURIComponent(id)}/show`,
        { method: 'POST' },
      ),
  })
}

export function useAgents() {
  return useQuery({
    queryKey: [...KEY, 'agents'],
    queryFn: () => call<AgentsData>('/agents'),
    refetchInterval: 5000,
  })
}

export function useAgentChange() {
  return useHandsoffMutation(
    ({
      name,
      action,
      tokensPerDay,
    }: {
      name: string
      action: AgentAction
      tokensPerDay?: number | null
    }) =>
      call(`/agents/${encodeURIComponent(name)}`, {
        method: 'POST',
        body: JSON.stringify({ action, tokensPerDay }),
      }),
  )
}

export function useWallet() {
  return useQuery({
    queryKey: [...KEY, 'wallet'],
    queryFn: () => call<Wallet>('/wallet'),
    refetchInterval: 10000,
  })
}

export function useSaveLimits() {
  return useHandsoffMutation((limits: SpendingLimits) =>
    call('/wallet/limits', { method: 'PUT', body: JSON.stringify(limits) }),
  )
}

/** The card goes straight into the browser's own card store; Juno keeps nothing. */
export function useAddCard() {
  return useHandsoffMutation((card: NewCard) =>
    call('/wallet/cards', { method: 'POST', body: JSON.stringify(card) }),
  )
}
