/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * The first thing Juno asks: connect your Claude. The chat's agent is Claude Code, signed in
 * with the person's own Claude account. Shown over the app until Claude is connected, and once
 * on the first launch even when it already is, so the person knows whose Claude does the work.
 */

import { CheckCircle2, ExternalLink, LoaderCircle } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Button } from '@/components/ui/button'

const CHAT_URL = 'http://127.0.0.1:9211'
const WELCOMED_KEY = 'juno.claude.welcomed'
const POLL_MS = 3000

interface ClaudeAuth {
  loggedIn: boolean
  email?: string
  plan?: string
  unknown?: boolean
}

/** Whether Claude is signed in, read from the chat bridge every few seconds. */
export function useClaudeAuth() {
  const [auth, setAuth] = useState<ClaudeAuth | null>(null)
  const [reachable, setReachable] = useState(true)
  useEffect(() => {
    let alive = true
    const read = async () => {
      try {
        const response = await fetch(`${CHAT_URL}/chat/auth`)
        const next = (await response.json()) as ClaudeAuth
        if (alive) {
          setAuth(next)
          setReachable(true)
        }
      } catch {
        if (alive) setReachable(false)
      }
    }
    read()
    const timer = setInterval(read, POLL_MS)
    return () => {
      alive = false
      clearInterval(timer)
    }
  }, [])
  return { auth, reachable }
}

export function ConnectClaude() {
  const { auth, reachable } = useClaudeAuth()
  const [welcomed, setWelcomed] = useState(
    () => localStorage.getItem(WELCOMED_KEY) === 'true',
  )
  const [opening, setOpening] = useState(false)

  // Still finding out, or the chat bridge isn't running: nothing to ask yet.
  if (!reachable || !auth || auth.unknown) return null
  if (auth.loggedIn && welcomed) return null

  const connect = async () => {
    setOpening(true)
    await fetch(`${CHAT_URL}/chat/connect`, { method: 'POST' }).catch(
      () => undefined,
    )
  }
  const carryOn = () => {
    localStorage.setItem(WELCOMED_KEY, 'true')
    setWelcomed(true)
  }

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="connect-claude-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-background/80 p-6 backdrop-blur-sm"
    >
      <div className="w-full max-w-[460px] rounded-2xl border border-border bg-card p-7 shadow-xl">
        <img
          src="/icons/juno.svg"
          alt=""
          aria-hidden
          className="mb-4 size-10 rounded-lg"
        />
        <h1
          id="connect-claude-title"
          className="font-extrabold text-[22px] text-ink tracking-[-0.02em]"
        >
          {auth.loggedIn ? 'Claude is connected' : 'Connect your Claude'}
        </h1>
        {auth.loggedIn ? (
          <>
            <p className="mt-2 text-[15px] text-muted-foreground">
              Your agent in Juno runs on your own Claude account, so tell it an
              errand in the chat on the right and it does it in this browser.
              Anything risky waits for your OK.
            </p>
            <p className="mt-4 flex items-center gap-2 rounded-lg bg-accent-tint px-3 py-2.5 text-[14px] text-accent-ink">
              <CheckCircle2 aria-hidden className="size-4 shrink-0" />
              Signed in as {auth.email ?? 'your Claude account'}
              {auth.plan ? ` (${auth.plan})` : ''}
            </p>
            <Button className="mt-6 w-full" onClick={carryOn}>
              Start using Juno
            </Button>
          </>
        ) : (
          <>
            <p className="mt-2 text-[15px] text-muted-foreground">
              Juno's agent is Claude. Sign in with your Claude account and you
              can tell it what to do in the chat: it drives this browser for
              you, and anything risky waits for your OK.
            </p>
            <Button
              className="mt-6 w-full"
              onClick={connect}
              disabled={opening}
            >
              {opening ? (
                <>
                  <LoaderCircle
                    aria-hidden
                    className="size-4 motion-safe:animate-spin"
                  />
                  Waiting for you to sign in…
                </>
              ) : (
                <>
                  <ExternalLink aria-hidden className="size-4" />
                  Connect Claude
                </>
              )}
            </Button>
            {opening && (
              <p className="mt-3 text-[13px] text-muted-foreground">
                A Claude sign-in page opens in your browser (and a small window
                for it). Sign in there; this screen moves on by itself. Nothing
                opened?{' '}
                <button
                  type="button"
                  className="underline underline-offset-4"
                  onClick={connect}
                >
                  Try again
                </button>
              </p>
            )}
          </>
        )}
      </div>
    </div>
  )
}
