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
import { AgentAvatar } from '@/components/juno/JunoParts'
import { OPEN_CHAT_EVENT } from '@/components/juno/StartComposer'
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

  // The start page's composer opens the chat so its steps are in view.
  useEffect(() => {
    const show = () => setOpen(true)
    window.addEventListener(OPEN_CHAT_EVENT, show)
    return () => window.removeEventListener(OPEN_CHAT_EVENT, show)
  }, [])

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
      className="sticky top-0 flex h-svh w-[360px] shrink-0 flex-col border-line border-l bg-card"
    >
      <header className="flex items-center gap-2 border-line border-b px-4 py-3">
        <p className="font-semibold text-[16px] text-ink">Chat</p>
        <span
          className="inline-flex items-center gap-1.5 rounded-full bg-paper px-2.5 py-1 text-[13px] text-ink-2"
          title={
            chat.connected
              ? 'Claude, on your own Claude plan'
              : 'Chat is starting'
          }
        >
          <AgentAvatar size={16} tint="transparent" />
          Claude
        </span>
        <span className="flex-1" />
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
          segments(chat.items).map((segment) =>
            segment.kind === 'steps' ? (
              <StepCard key={segment.items[0].id} items={segment.items} />
            ) : (
              <Bubble key={segment.item.id} item={segment.item} />
            ),
          )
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

      <form onSubmit={submit} className="p-3">
        <div className="flex items-end gap-2 rounded-[14px] border border-line bg-card p-2.5 shadow-[0_1px_2px_rgb(0_0_0/0.04)] focus-within:border-violet">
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
            placeholder="Tell Claude what to do…"
            aria-label="Message"
            className="max-h-40 min-h-[44px] flex-1 resize-none bg-transparent px-1 text-[14px] outline-none placeholder:text-muted-foreground"
          />
          {chat.busy ? (
            <button
              type="button"
              onClick={() => chat.stop()}
              title="Stop"
              aria-label="Stop"
              className="grid size-9 place-items-center rounded-full bg-ink-3 text-white"
            >
              <Square aria-hidden className="size-4" />
            </button>
          ) : (
            <button
              type="submit"
              disabled={!draft.trim()}
              title="Send"
              aria-label="Send"
              className="grid size-9 place-items-center rounded-full bg-violet text-white disabled:opacity-40"
            >
              <ArrowUp aria-hidden className="size-4" />
            </button>
          )}
        </div>
      </form>
    </aside>
  )
}

type Segment =
  | { kind: 'steps'; items: ChatItem[] }
  | { kind: 'one'; item: ChatItem }

/** Runs of tool steps become one step card; everything else stays a message. */
function segments(items: ChatItem[]): Segment[] {
  const out: Segment[] = []
  for (const item of items) {
    const last = out[out.length - 1]
    if (item.role === 'tool') {
      if (last?.kind === 'steps') last.items.push(item)
      else out.push({ kind: 'steps', items: [item] })
    } else {
      out.push({ kind: 'one', item })
    }
  }
  return out
}

/** The agent's steps as one card: a check for each done step, a violet dot for the live one. */
function StepCard({ items }: { items: ChatItem[] }) {
  return (
    <ul className="space-y-2 rounded-[12px] border border-line bg-card px-3.5 py-3">
      {items.map((item) => {
        const done = item.status === 'completed'
        const failed = item.status === 'failed'
        return (
          <li
            key={item.id}
            className={cn(
              'flex items-center gap-2 text-[13.5px] text-ink-2',
              !done && !failed && 'font-medium text-violet-ink',
              failed && 'text-amber-ink',
            )}
          >
            {done ? (
              <Check aria-hidden className="size-3.5 shrink-0 text-ink-3" />
            ) : failed ? (
              <X aria-hidden className="size-3.5 shrink-0" />
            ) : (
              <span
                aria-hidden
                className="mx-[3px] inline-block size-2 shrink-0 animate-pulse-dot rounded-full bg-violet"
              />
            )}
            <span className="min-w-0 truncate">{item.text}</span>
          </li>
        )
      })}
    </ul>
  )
}

function Bubble({ item }: { item: ChatItem }) {
  if (item.role === 'user') {
    return (
      <div className="ml-8 whitespace-pre-wrap rounded-[14px] rounded-br-[4px] bg-violet px-3.5 py-2.5 text-[14px] text-white">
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
