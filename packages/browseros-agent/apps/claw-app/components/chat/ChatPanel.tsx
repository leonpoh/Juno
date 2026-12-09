/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Juno's chat: the person types an errand, and the agent behind it (Claude Code, run by the
 * local juno-chat bridge) drives this browser through Juno's tools. Risky steps still stop in
 * the Inbox. Docked on the right of every Juno page.
 */

import {
  ArrowUp,
  Check,
  LoaderCircle,
  MessageSquarePlus,
  PanelRightClose,
  PanelRightOpen,
  Square,
  X,
} from 'lucide-react'
import { type FormEvent, useEffect, useRef, useState } from 'react'
import { MessageResponse } from '@/components/ai-elements/message'
import { cn } from '@/lib/utils'
import { useAllowInbox } from '@/modules/handsoff/handsoff.api'
import { byLane } from '@/modules/handsoff/handsoff.helpers'
import { ItemCard } from '@/screens/handsoff/Inbox'

const CHAT_URL = 'http://127.0.0.1:9211'
const OPEN_KEY = 'juno.chat.open'

interface ChatItem {
  id: string
  role: 'user' | 'agent' | 'tool' | 'note'
  text: string
  status?: string
}

type ChatEvent =
  | { type: 'state'; items: ChatItem[]; busy: boolean; startedMs: number }
  | { type: 'item'; item: ChatItem }
  | { type: 'busy'; busy: boolean }
  | { type: 'reset'; startedMs: number }

function useChat() {
  const [items, setItems] = useState<ChatItem[]>([])
  const [busy, setBusy] = useState(false)
  const [connected, setConnected] = useState(false)
  const [startedMs, setStartedMs] = useState(() => Date.now())

  useEffect(() => {
    const source = new EventSource(`${CHAT_URL}/chat/events`)
    source.onopen = () => setConnected(true)
    source.onerror = () => setConnected(false)
    source.onmessage = (message) => {
      const event = JSON.parse(message.data) as ChatEvent
      if (event.type === 'state') {
        setItems(event.items)
        setBusy(event.busy)
        setStartedMs(event.startedMs)
      } else if (event.type === 'item') {
        setItems((current) => {
          const at = current.findIndex((item) => item.id === event.item.id)
          if (at === -1) return [...current, event.item]
          const next = current.slice()
          next[at] = event.item
          return next
        })
      } else if (event.type === 'busy') {
        setBusy(event.busy)
      } else if (event.type === 'reset') {
        setItems([])
        setStartedMs(event.startedMs)
      }
    }
    return () => source.close()
  }, [])

  const post = (path: string, body?: unknown) =>
    fetch(`${CHAT_URL}${path}`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    })

  return {
    items,
    busy,
    connected,
    startedMs,
    send: (text: string) => post('/chat/prompt', { text }),
    stop: () => post('/chat/cancel'),
    fresh: () => post('/chat/new'),
  }
}

export function ChatPanel() {
  const [open, setOpen] = useState(
    () => localStorage.getItem(OPEN_KEY) !== 'false',
  )
  const chat = useChat()
  const [draft, setDraft] = useState('')
  const endRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    localStorage.setItem(OPEN_KEY, String(open))
  }, [open])

  const count = chat.items.length
  const lastText = chat.items[count - 1]?.text
  // Keeps the newest message in view as the agent streams.
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll when messages change
  useEffect(() => {
    endRef.current?.scrollIntoView({ block: 'end' })
  }, [count, lastText])

  const submit = (event?: FormEvent) => {
    event?.preventDefault()
    const text = draft.trim()
    if (!text || chat.busy) return
    setDraft('')
    chat.send(text)
  }

  if (!open) {
    return (
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="fixed right-4 bottom-4 z-40 inline-flex items-center gap-2 rounded-full bg-primary px-4 py-2.5 font-semibold text-[14px] text-primary-foreground shadow-lg"
      >
        <PanelRightOpen aria-hidden className="size-4" />
        Chat
      </button>
    )
  }

  return (
    <aside
      aria-label="Chat"
      className="sticky top-0 flex h-svh w-[360px] shrink-0 flex-col border-border border-l bg-sidebar"
    >
      <header className="flex items-center gap-2 border-border border-b px-4 py-3">
        <div className="min-w-0 flex-1">
          <p className="font-semibold text-[15px] text-ink">Chat</p>
          <p className="truncate text-[12px] text-muted-foreground">
            {chat.connected
              ? 'Tell your agent what to do in the browser'
              : 'Chat is starting…'}
          </p>
        </div>
        <button
          type="button"
          onClick={() => chat.fresh()}
          title="New chat"
          aria-label="New chat"
          className="rounded-md p-1.5 text-ink-3 hover:bg-accent-tint"
        >
          <MessageSquarePlus aria-hidden className="size-[18px]" />
        </button>
        <button
          type="button"
          onClick={() => setOpen(false)}
          title="Hide chat"
          aria-label="Hide chat"
          className="rounded-md p-1.5 text-ink-3 hover:bg-accent-tint"
        >
          <PanelRightClose aria-hidden className="size-[18px]" />
        </button>
      </header>

      <div className="flex-1 space-y-3 overflow-y-auto px-4 py-4">
        {count === 0 ? (
          <div className="mt-8 space-y-2 text-center text-[13.5px] text-muted-foreground">
            <p className="font-medium text-ink">What should your agent do?</p>
            <p>
              For example: "Find a desk lamp under $50 on the practice shop".
              Anything risky, like paying or submitting, waits for your OK in
              the Inbox.
            </p>
          </div>
        ) : (
          chat.items.map((item) => <Bubble key={item.id} item={item} />)
        )}
        <AsksInChat sinceMs={chat.startedMs} />
        {chat.busy && (
          <p className="flex items-center gap-2 text-[13px] text-muted-foreground">
            <LoaderCircle
              aria-hidden
              className="size-4 motion-safe:animate-spin"
            />
            Working…
          </p>
        )}
        <div ref={endRef} />
      </div>

      <form onSubmit={submit} className="border-border border-t p-3">
        <div className="flex items-end gap-2 rounded-xl border border-border bg-card p-2 focus-within:border-primary">
          <textarea
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter' && !event.shiftKey) {
                event.preventDefault()
                submit()
              }
            }}
            rows={2}
            placeholder="Tell your agent what to do…"
            aria-label="Message"
            className="max-h-40 min-h-[44px] flex-1 resize-none bg-transparent px-1 text-[14px] outline-none placeholder:text-muted-foreground"
          />
          {chat.busy ? (
            <button
              type="button"
              onClick={() => chat.stop()}
              title="Stop"
              aria-label="Stop"
              className="rounded-lg bg-ink-3 p-2 text-white"
            >
              <Square aria-hidden className="size-4" />
            </button>
          ) : (
            <button
              type="submit"
              disabled={!draft.trim()}
              title="Send"
              aria-label="Send"
              className="rounded-lg bg-primary p-2 text-primary-foreground disabled:opacity-40"
            >
              <ArrowUp aria-hidden className="size-4" />
            </button>
          )}
        </div>
      </form>
    </aside>
  )
}

function Bubble({ item }: { item: ChatItem }) {
  if (item.role === 'user') {
    return (
      <div className="ml-8 whitespace-pre-wrap rounded-2xl rounded-br-md bg-primary px-3.5 py-2.5 text-[14px] text-primary-foreground">
        {item.text}
      </div>
    )
  }
  if (item.role === 'tool') {
    const failed = item.status === 'failed'
    const done = item.status === 'completed'
    return (
      <p
        className={cn(
          'flex items-center gap-1.5 text-[12.5px] text-muted-foreground',
          failed && 'text-amber-ink',
        )}
      >
        {done ? (
          <Check aria-hidden className="size-3.5" />
        ) : failed ? (
          <X aria-hidden className="size-3.5" />
        ) : (
          <LoaderCircle
            aria-hidden
            className="size-3.5 motion-safe:animate-spin"
          />
        )}
        {item.text}
      </p>
    )
  }
  if (item.role === 'note') {
    return (
      <p className="rounded-lg bg-amber-tint px-3 py-2 text-[13px] text-amber-ink">
        {item.text}
      </p>
    )
  }
  return (
    <div className="mr-2 text-[14px] text-ink leading-relaxed [&_ol]:pl-5 [&_table]:text-[13px] [&_ul]:pl-5">
      <MessageResponse>{item.text}</MessageResponse>
    </div>
  )
}

/**
 * What the agents need from the person since this chat started, with the same buttons as the
 * Inbox (Approve, Show me, Decline…), so it can be answered without leaving the chat.
 */
function AsksInChat({ sinceMs }: { sinceMs: number }) {
  const inbox = useAllowInbox()
  const pending = (inbox.data?.groups ?? [])
    .flatMap((group) => group.items)
    .filter((item) => item.state === 'pending' && item.createdMs >= sinceMs)
  const lanes = byLane(pending)
  const asks = [...lanes.approve, ...lanes.do, ...lanes.answer]
  if (asks.length === 0) return null
  return (
    <section aria-label="Needs you" className="space-y-2">
      <p className="font-semibold text-[12px] text-amber-ink uppercase tracking-[0.06em]">
        Needs you
      </p>
      {asks.map((item) => (
        <ItemCard key={item.id} item={item} compact />
      ))}
    </section>
  )
}
