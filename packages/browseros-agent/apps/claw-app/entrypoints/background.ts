import { registerDiagnostics } from '@browseros/diagnostics/extension'
/**
 * @license
 * Copyright 2025 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { defineBackground } from 'wxt/utils/define-background'
import { resolveBrowserOSServerBaseUrl } from '@/modules/api/browseros-ports'
import { type Attention, registerAttention } from '@/modules/attention/register'
import { createRecordingsRelay } from '@/modules/recorder'
import { type AgentTabAction, agentOnTab } from '@/modules/takeover/agent-bar'
import type { TakeoverResolveMessage } from '@/modules/takeover/takeover.types'
import { createTakeoverBridge } from '@/modules/takeover/takeover-bridge'
import { registerExtensionUpdates } from '@/modules/updates/register'

/** Supplies Chrome's trusted tab/document identity to the durable recorder relay. */
export default defineBackground(() => {
  registerExtensionUpdates()
  registerDiagnostics('browseros-neo', resolveBrowserOSServerBaseUrl)
  const relay = createRecordingsRelay({
    resolveServerBaseUrl: resolveBrowserOSServerBaseUrl,
  })
  const requestResnapshot = (tabId: number) => {
    // Tabs can disappear between recovery detection and message delivery.
    try {
      void chrome.tabs
        .sendMessage(tabId, { type: 'recorder-resnapshot' })
        .catch(() => {})
    } catch {}
  }
  const requestStop = (tabId: number) => {
    // The tab's session has ended; stop recording it through the cleanup grace.
    try {
      void chrome.tabs
        .sendMessage(tabId, { type: 'recorder-stop' })
        .catch(() => {})
    } catch {}
  }

  relay.onTabRecoveredAfterLoss(requestResnapshot)
  relay.onTabRecordingRetired(requestStop)
  void relay.start().catch((error) => {
    console.warn('[browseros-claw replay] durable outbox startup failed', error)
  })

  // Answers the in-page takeover bar: whether the sender's tab is the one a
  // parked agent is blocked on, and relays the human's Hand back.
  // Help alerts ride on every live-sessions read the takeover bar makes, and
  // look on their own when no page is polling.
  let attention: Attention | null = null
  const takeover = createTakeoverBridge({
    resolveServerBaseUrl: resolveBrowserOSServerBaseUrl,
    onLiveSessions: (sessions) => attention?.sync(sessions),
  })
  attention = registerAttention({
    resolveServerBaseUrl: resolveBrowserOSServerBaseUrl,
    liveSessions: takeover.liveSessions,
  })
  // Juno's agent roster, for the top bar's Pause and Take over. Read briefly cached, since
  // every open tab polls.
  let roster: { at: number; paused: Set<string> } | null = null
  const handsoff = async (path: string, init?: RequestInit) =>
    fetch(`${await resolveBrowserOSServerBaseUrl()}/api/v1/handsoff${path}`, {
      ...init,
      headers: { 'content-type': 'application/json' },
    })
  const flat = (name: string) =>
    name
      .toLowerCase()
      .replace(/[^a-z0-9]/g, '')
      .startsWith('claude')
      ? 'claude'
      : name.toLowerCase()
  const agentPaused = async (key: string): Promise<boolean> => {
    if (!roster || Date.now() - roster.at > 1500) {
      const body = (await (await handsoff('/agents')).json()) as {
        agents: { name: string; paused: boolean }[]
      }
      roster = {
        at: Date.now(),
        paused: new Set(
          body.agents.filter((a) => a.paused).map((a) => flat(a.name)),
        ),
      }
    }
    return roster.paused.has(flat(key))
  }
  // The newest step of a session, for the bar's "what it is doing now".
  const latestStep = new Map<string, { at: number; step?: string }>()
  const currentStep = async (session: string): Promise<string | undefined> => {
    const cached = latestStep.get(session)
    if (cached && Date.now() - cached.at < 1500) return cached.step
    const body = (await (
      await handsoff(`/steps?limit=1&session=${encodeURIComponent(session)}`)
    ).json()) as { steps: { step?: string; action: string }[] }
    const last = body.steps[0]
    // The agent's own words for the step, else what it did: "Open a page on shop.com".
    const words = (last?.step || last?.action || '')
      .replace(/\s*\([a-z_]+\)$/, '')
      .trim()
    const step = words
      ? words.charAt(0).toUpperCase() + words.slice(1)
      : undefined
    latestStep.set(session, { at: Date.now(), step })
    return step
  }
  const setAgentPaused = async (key: string, action: 'pause' | 'resume') => {
    await handsoff(`/agents/${encodeURIComponent(key)}`, {
      method: 'POST',
      body: JSON.stringify({ action }),
    })
    roster = null
  }

  chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
    const takeoverMessage = message as { type?: unknown }
    if (takeoverMessage.type === 'takeover-poll') {
      const tabId = sender.tab?.id
      if (typeof tabId !== 'number') {
        sendResponse({ active: false })
        return false
      }
      void takeover
        .pollForTab(tabId)
        .then(sendResponse)
        .catch(() => sendResponse({ active: false }))
      return true
    }
    if (takeoverMessage.type === 'agent-tab-poll') {
      const tabId = sender.tab?.id
      if (typeof tabId !== 'number') {
        sendResponse({ agent: null })
        return false
      }
      void (async () => {
        const agent = agentOnTab(await takeover.liveSessions(), tabId)
        if (agent) agent.paused = await agentPaused(agent.key)
        if (agent?.session && agent.active && !agent.paused)
          agent.step = await currentStep(agent.session).catch(() => undefined)
        return agent
      })()
        .then((agent) => sendResponse({ agent }))
        .catch(() => sendResponse({ agent: null }))
      return true
    }
    if (takeoverMessage.type === 'agent-tab-action') {
      const { key, action } = message as AgentTabAction
      void setAgentPaused(key, action)
        .then(() => sendResponse({ ok: true }))
        .catch(() => sendResponse({ ok: false }))
      return true
    }
    if (takeoverMessage.type === 'takeover-resolve') {
      const { sessionId, note } = message as TakeoverResolveMessage
      void takeover
        .resolve(sessionId, note)
        .then(() => sendResponse({ ok: true }))
        .catch(() => sendResponse({ ok: false }))
      return true
    }
    return false
  })

  chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
    const recorderMessage = message as {
      type?: unknown
      ndjson?: unknown
      hasGap?: unknown
    }
    const tabId = sender.tab?.id
    const documentId = sender.documentId
    if (
      recorderMessage.type !== 'recorder-events' ||
      typeof recorderMessage.ndjson !== 'string' ||
      typeof recorderMessage.hasGap !== 'boolean' ||
      typeof tabId !== 'number' ||
      typeof documentId !== 'string'
    ) {
      return false
    }
    void relay
      .post(tabId, documentId, recorderMessage.ndjson, recorderMessage.hasGap)
      .then(() => sendResponse({ persisted: true }))
      .catch(() => sendResponse({ persisted: false }))
    return true
  })
})
