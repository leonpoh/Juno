/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Shows the "Claude is working in this tab" bar across the top of any tab an agent is using.
 * Like the takeover bar, it asks the background (which reads the live sessions) about its own
 * tab rather than calling the server from the page.
 */

import { createShadowRootUi } from 'wxt/utils/content-script-ui/shadow-root'
import { defineContentScript } from 'wxt/utils/define-content-script'
import {
  AGENT_BAR_CSS,
  type AgentBar,
  type AgentTabPollResponse,
  createAgentBar,
} from '@/modules/takeover/agent-bar'

const POLL_INTERVAL_MS = 2000

export default defineContentScript({
  matches: ['<all_urls>'],
  runAt: 'document_idle',
  allFrames: false,
  async main(ctx) {
    const ui = await createShadowRootUi<AgentBar>(ctx, {
      name: 'juno-agent-bar',
      position: 'overlay',
      alignment: 'top-left',
      zIndex: 2147483000,
      anchor: 'body',
      css: AGENT_BAR_CSS,
      onMount: (container) =>
        createAgentBar(container, (key, action) => {
          void chrome.runtime
            .sendMessage({ type: 'agent-tab-action', key, action })
            .then(() => poll())
            .catch(() => {})
        }),
      onRemove: (mounted) => mounted?.destroy(),
    })
    ui.mount()

    async function poll() {
      if (document.visibilityState !== 'visible') return
      let response: AgentTabPollResponse | undefined
      try {
        response = (await chrome.runtime.sendMessage({
          type: 'agent-tab-poll',
        })) as AgentTabPollResponse | undefined
      } catch {
        response = undefined
      }
      ui.mounted?.update(response?.agent ?? null)
    }

    const timer = setInterval(() => void poll(), POLL_INTERVAL_MS)
    ctx.addEventListener(document, 'visibilitychange', () => void poll())
    ctx.onInvalidated(() => {
      clearInterval(timer)
      ui.remove()
    })
    void poll()
  },
})
