/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * The start page's big box: "What should your agents do?", with a few ideas to tap. Sends to
 * the same chat as the side panel and opens it, so the person can watch the steps.
 */

import { ArrowUp } from 'lucide-react'
import { type FormEvent, useState } from 'react'

const CHAT_URL = 'http://127.0.0.1:9211'
export const OPEN_CHAT_EVENT = 'juno:open-chat'

const IDEAS = [
  'Find a desk lamp under $50 on the practice shop',
  'Find 3 product roles on the practice job board',
  'Check my inbox for anything that needs a reply',
]

export function StartComposer() {
  const [draft, setDraft] = useState('')
  const [sending, setSending] = useState(false)
  const [error, setError] = useState('')

  const send = async (text: string) => {
    const message = text.trim()
    if (!message || sending) return
    setSending(true)
    setError('')
    window.dispatchEvent(new Event(OPEN_CHAT_EVENT))
    try {
      const res = await fetch(`${CHAT_URL}/chat/prompt`, {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ text: message }),
      })
      if (res.status === 409)
        setError('Claude is still on the last task. Try again in a moment.')
      else if (!res.ok)
        setError("Chat isn't answering yet. It starts with Juno.")
      else setDraft('')
    } catch {
      setError("Chat isn't answering yet. It starts with Juno.")
    } finally {
      setSending(false)
    }
  }

  const submit = (event: FormEvent) => {
    event.preventDefault()
    void send(draft)
  }

  return (
    <section aria-label="Start a task" className="mx-auto mt-6 max-w-[720px]">
      <h2 className="text-center font-semibold text-[26px] text-ink tracking-[-0.02em]">
        What should your agents do?
      </h2>
      <form
        onSubmit={submit}
        className="mt-5 flex items-end gap-2 rounded-[16px] border border-line bg-card p-3 shadow-[0_2px_8px_rgb(0_0_0/0.05)] focus-within:border-violet"
      >
        <textarea
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === 'Enter' && !event.shiftKey) {
              event.preventDefault()
              void send(draft)
            }
          }}
          rows={2}
          placeholder="Describe a task. Claude does it in your browser and asks before paying or submitting."
          aria-label="Task"
          className="min-h-[52px] flex-1 resize-none bg-transparent px-1.5 text-[15.5px] text-ink outline-none placeholder:text-ink-3"
        />
        <button
          type="submit"
          disabled={!draft.trim() || sending}
          aria-label="Start"
          className="grid size-10 shrink-0 place-items-center rounded-full bg-violet text-white disabled:opacity-40"
        >
          <ArrowUp aria-hidden className="size-[18px]" />
        </button>
      </form>
      {error && (
        <p
          role="alert"
          className="mt-2 text-center text-[13.5px] text-amber-ink"
        >
          {error}
        </p>
      )}
      <div className="mt-4 flex flex-wrap justify-center gap-2">
        {IDEAS.map((idea) => (
          <button
            key={idea}
            type="button"
            onClick={() => setDraft(idea)}
            className="rounded-full border border-line bg-card px-3.5 py-1.5 text-[13.5px] text-ink-2 hover:border-violet hover:text-violet-ink"
          >
            {idea}
          </button>
        ))}
      </div>
    </section>
  )
}
