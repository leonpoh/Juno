/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Spending: money and tokens under one limit model.
 *
 * Money. Cards live in the browser's own encrypted card store; this page lists their labels
 * ("Visa ·· 4242") and adds new ones straight into that store. Juno keeps no card number and no
 * agent ever sees one: when a payment is approved in the Inbox, the browser fills the saved card
 * itself. Limits (per payment, per day, per errand) decide what may even be asked; every payment
 * is approved once, in the Approve lane, and lapses after 15 minutes.
 *
 * Tokens. Agents report the model tokens they use; each agent's daily allowance is set on the
 * Agents page, and going past it is an Approve item like money. Subscription use is listed as
 * "not metered here".
 */

import { CreditCard, Lock } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Link } from 'react-router'
import { Page } from '@/components/layout/Page'
import { PageHeader } from '@/components/layout/PageHeader'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { cn } from '@/lib/utils'
import {
  useAddCard,
  useAgents,
  useHandsoffLive,
  useSaveLimits,
  useWallet,
} from '@/modules/handsoff/handsoff.api'
import { ago, formatTokens, money } from '@/modules/handsoff/handsoff.helpers'
import type {
  PaymentStatus,
  SpendingLimits,
} from '@/modules/handsoff/handsoff.types'

const PAYMENT_LABEL: Record<PaymentStatus, string> = {
  requested: 'Waiting for you',
  approved: 'Approved',
  declined: 'Declined',
  paid: 'Paid',
  expired: 'Lapsed',
  not_completed: 'Not completed',
}

export function Spending() {
  useHandsoffLive()
  return (
    <Page>
      <PageHeader
        title="Spending"
        lede="Money and tokens, with limits. Agents pay only with your approval, and never see your card."
      />
      <Cards />
      <Limits />
      <Payments />
      <Tokens />
    </Page>
  )
}

function Cards() {
  const wallet = useWallet()
  const [adding, setAdding] = useState(false)
  const cards = wallet.data?.cards ?? []
  return (
    <section aria-label="Cards" className="grid gap-3">
      <header className="flex items-center gap-3">
        <h2 className="font-semibold">Cards</h2>
        <span className="inline-flex items-center gap-1 text-muted-foreground text-xs">
          <Lock className="size-3" /> Kept in the browser's encrypted card store
        </span>
        <span className="flex-1" />
        <Button size="sm" variant="outline" onClick={() => setAdding(!adding)}>
          <CreditCard /> Add a card
        </Button>
      </header>
      {wallet.data?.cardsError && (
        <p className="text-muted-foreground text-sm">
          {wallet.data.cardsError}
        </p>
      )}
      {wallet.isSuccess && cards.length === 0 && !wallet.data?.cardsError && (
        <p className="text-muted-foreground text-sm">
          No card saved yet. Agents can't pay for anything until you add one.
        </p>
      )}
      <div className="grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-3">
        {cards.map((card) => (
          <div
            key={card.cardId}
            className={cn(
              'rounded-xl border bg-gradient-to-br from-card to-muted/60 p-4',
              card.expired && 'opacity-60',
            )}
          >
            <p className="font-semibold capitalize">
              {card.network} ·· {card.lastFour}
            </p>
            <p className="mt-1 text-muted-foreground text-xs">
              {card.nickname || card.name} · expires{' '}
              {String(card.expiryMonth).padStart(2, '0')}/{card.expiryYear}
              {card.expired && ' (expired)'}
            </p>
          </div>
        ))}
      </div>
      {adding && <AddCard onDone={() => setAdding(false)} />}
    </section>
  )
}

/**
 * The person types the card here, on Juno's own page; it is posted to the local Juno service,
 * which hands it straight to the browser's card store. The fields are cleared at once, and the
 * security code is never asked for (the shop asks, and the person types it there).
 */
function AddCard({ onDone }: { onDone: () => void }) {
  const add = useAddCard()
  const [number, setNumber] = useState('')
  const [expiry, setExpiry] = useState('')
  const [name, setName] = useState('')
  const [problem, setProblem] = useState<string | null>(null)
  return (
    <form
      className="flex flex-wrap items-end gap-2 rounded-xl border bg-muted/30 p-3"
      autoComplete="off"
      onSubmit={(event) => {
        event.preventDefault()
        const [month, year] = expiry
          .split('/')
          .map((p) => Number.parseInt(p, 10))
        if (!month || !year) {
          setProblem('Expiry as MM/YY, for example 08/29.')
          return
        }
        add.mutate(
          {
            number: number.replaceAll(/\D/g, ''),
            expiryMonth: month,
            expiryYear: year < 100 ? 2000 + year : year,
            name: name.trim() || undefined,
          },
          {
            onSuccess: () => onDone(),
            onError: (error) => setProblem(error.message),
          },
        )
        setNumber('')
      }}
    >
      <label htmlFor="card-number" className="grid gap-1 text-xs">
        Card number
        <Input
          id="card-number"
          inputMode="numeric"
          autoComplete="cc-number"
          value={number}
          onChange={(e) => setNumber(e.target.value)}
          placeholder="1234 5678 9012 3456"
        />
      </label>
      <label htmlFor="card-expiry" className="grid w-24 gap-1 text-xs">
        Expiry
        <Input
          id="card-expiry"
          autoComplete="cc-exp"
          value={expiry}
          onChange={(e) => setExpiry(e.target.value)}
          placeholder="MM/YY"
        />
      </label>
      <label htmlFor="card-name" className="grid gap-1 text-xs">
        Name on card
        <Input
          id="card-name"
          autoComplete="cc-name"
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
      </label>
      <Button type="submit" disabled={add.isPending}>
        Save in the browser
      </Button>
      {problem && (
        <p className="basis-full text-rose-700 text-sm dark:text-rose-300">
          {problem}
        </p>
      )}
    </form>
  )
}

function Limits() {
  const wallet = useWallet()
  const save = useSaveLimits()
  const limits = wallet.data?.limits
  const [draft, setDraft] = useState<SpendingLimits | null>(null)
  useEffect(() => {
    if (limits && !draft) setDraft(limits)
  }, [limits, draft])
  if (!draft) return null
  const field = (key: 'perPayment' | 'perDay' | 'perErrand', label: string) => (
    <label htmlFor={`limit-${key}`} className="grid gap-1 text-xs">
      {label}
      <Input
        id={`limit-${key}`}
        inputMode="decimal"
        value={(draft[key] / 100).toString()}
        onChange={(e) => {
          const value = Math.round(
            Number.parseFloat(e.target.value || '0') * 100,
          )
          if (Number.isFinite(value)) setDraft({ ...draft, [key]: value })
        }}
      />
    </label>
  )
  return (
    <section aria-label="Limits" className="mt-8">
      <h2 className="mb-1 font-semibold">Limits</h2>
      <p className="mb-3 text-muted-foreground text-sm">
        Agents can't even ask to pay above these. Every payment still waits for
        your OK.
      </p>
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(event) => {
          event.preventDefault()
          save.mutate(draft)
        }}
      >
        <label htmlFor="limit-currency" className="grid w-24 gap-1 text-xs">
          Currency
          <Input
            id="limit-currency"
            value={draft.currency}
            onChange={(e) =>
              setDraft({ ...draft, currency: e.target.value.toUpperCase() })
            }
          />
        </label>
        {field('perPayment', 'Per payment')}
        {field('perDay', 'Per day')}
        {field('perErrand', 'Per errand')}
        <Button type="submit" variant="outline" disabled={save.isPending}>
          Save limits
        </Button>
      </form>
    </section>
  )
}

function Payments() {
  const wallet = useWallet()
  const payments = [...(wallet.data?.payments ?? [])].sort(
    (a, b) => b.createdMs - a.createdMs,
  )
  if (payments.length === 0) return null
  return (
    <section aria-label="Payments" className="mt-8">
      <h2 className="mb-2 font-semibold">Payments</h2>
      <div className="divide-y rounded-xl border">
        {payments.map((p) => (
          <div
            key={p.id}
            className="flex flex-wrap items-center gap-3 px-4 py-2.5 text-sm"
          >
            <span className="w-28 shrink-0 font-medium tabular-nums">
              {money(p.amount, p.currency)}
            </span>
            <span className="min-w-0 flex-1">
              {p.merchant}
              {p.items.length > 0 && (
                <span className="text-muted-foreground">
                  {' '}
                  · {p.items.join(', ')}
                </span>
              )}
            </span>
            <span className="text-muted-foreground text-xs">
              {p.cardLabel} · {p.agent} · {ago(p.createdMs)}
            </span>
            <span className="w-28 text-right text-xs">
              {PAYMENT_LABEL[p.status]}
            </span>
          </div>
        ))}
      </div>
    </section>
  )
}

function Tokens() {
  const agents = useAgents()
  const roster = (agents.data?.agents ?? []).filter((a) => !a.parent)
  const ledger = agents.data?.ledger ?? []
  return (
    <section aria-label="Tokens" className="mt-8">
      <header className="mb-2 flex items-baseline gap-3">
        <h2 className="font-semibold">Tokens</h2>
        <span className="text-muted-foreground text-sm">
          Allowances are set per agent.
        </span>
        <span className="flex-1" />
        <Link
          to="/agents"
          className="text-sm underline-offset-4 hover:underline"
        >
          Agents
        </Link>
      </header>
      {roster.length === 0 ? (
        <p className="text-muted-foreground text-sm">
          No agent has reported token use yet.
        </p>
      ) : (
        <div className="grid gap-1.5 text-sm">
          {roster.map((agent) => (
            <div
              key={agent.name}
              className="flex flex-wrap items-baseline gap-2"
            >
              <span className="w-40 truncate font-medium">{agent.name}</span>
              <span className="tabular-nums">
                {formatTokens(agent.tokensToday)}
              </span>
              <span className="text-muted-foreground">
                {agent.allowanceToday
                  ? `of ${formatTokens(agent.allowanceToday)} today`
                  : 'today, no limit'}
              </span>
              {agent.unmeteredToday > 0 && (
                <span className="text-muted-foreground text-xs">
                  + {formatTokens(agent.unmeteredToday)} not metered here
                </span>
              )}
            </div>
          ))}
        </div>
      )}
      {ledger.length > 0 && (
        <details className="mt-3">
          <summary className="cursor-pointer text-muted-foreground text-sm">
            Latest reports
          </summary>
          <ol className="mt-2 grid gap-1 text-xs">
            {ledger.slice(0, 50).map((use) => (
              <li
                key={`${use.atMs}-${use.agent}-${use.input}-${use.output}`}
                className="flex gap-2"
              >
                <span className="w-20 text-muted-foreground">
                  {ago(use.atMs)}
                </span>
                <span className="w-40 truncate">{use.agent}</span>
                <span className="tabular-nums">
                  {formatTokens(use.input + use.output)}
                </span>
                <span className="text-muted-foreground">
                  {use.model ?? ''}
                  {use.metered ? '' : ' · not metered here'}
                </span>
              </li>
            ))}
          </ol>
        </details>
      )}
    </section>
  )
}
