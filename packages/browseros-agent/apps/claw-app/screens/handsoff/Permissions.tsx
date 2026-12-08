/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * The permission ledger: every standing rule and remembered grant in one list, each revocable in
 * one click, plus a form for new rules and the consent audit (every hold, decision, rule match
 * and refusal, with who decided). The browser enforces these rules; agents cannot change them.
 */

import { Trash2 } from 'lucide-react'
import { useState } from 'react'
import { Page } from '@/components/layout/Page'
import { PageHeader } from '@/components/layout/PageHeader'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { cn } from '@/lib/utils'
import {
  useConsentAudit,
  useRevokeRule,
  useRules,
  useSaveRule,
} from '@/modules/handsoff/handsoff.api'
import {
  ago,
  EFFECT_LABEL,
  scopeLabel,
  sortRules,
} from '@/modules/handsoff/handsoff.helpers'
import type { Effect, Rule } from '@/modules/handsoff/handsoff.types'

const EFFECT_TONE: Record<Effect, string> = {
  allow: 'text-emerald-700 dark:text-emerald-300',
  ask: 'text-amber-700 dark:text-amber-300',
  never: 'text-rose-700 dark:text-rose-300',
}

export function Permissions() {
  const rules = useRules()
  const audit = useConsentAudit(100)
  const revoke = useRevokeRule()
  const sorted = sortRules(rules.data?.rules ?? [])
  return (
    <Page>
      <PageHeader
        title="Permissions"
        back={{ to: '/', label: 'Mission control' }}
        lede="What agents may do without asking, must ask about, or may never do. The browser enforces these; agents can't get around them."
      />
      <NewRule kinds={rules.data?.kinds ?? []} />
      <section aria-label="Rules" className="mt-6">
        <h2 className="mb-2 font-semibold">Rules and grants</h2>
        <div className="divide-y rounded-xl border">
          {sorted.map((rule) => (
            <RuleRow
              key={rule.id}
              rule={rule}
              onRevoke={() => revoke.mutate(rule.id)}
            />
          ))}
        </div>
      </section>
      <section aria-label="Audit" className="mt-8">
        <h2 className="mb-2 font-semibold">What was asked and decided</h2>
        <ol className="grid gap-1 text-sm">
          {(audit.data?.records ?? []).map((record) => (
            <li
              key={`${record.atMs}-${record.action}-${record.event}`}
              className="flex flex-wrap gap-x-2 border-b py-1.5"
            >
              <span className="w-20 shrink-0 text-muted-foreground tabular-nums">
                {ago(record.atMs)}
              </span>
              <span className="font-medium">
                {record.event.replaceAll('_', ' ')}
              </span>
              <span className="min-w-0 flex-1">{record.action}</span>
              <span className="text-muted-foreground">
                by {record.decidedBy}
                {record.rule ? ` · ${record.rule}` : ''}
              </span>
            </li>
          ))}
        </ol>
      </section>
    </Page>
  )
}

function RuleRow({ rule, onRevoke }: { rule: Rule; onRevoke: () => void }) {
  return (
    <div className="flex flex-wrap items-center gap-3 px-4 py-2.5 text-sm">
      <span
        className={cn('w-28 shrink-0 font-semibold', EFFECT_TONE[rule.effect])}
      >
        {EFFECT_LABEL[rule.effect]}
      </span>
      <span className="min-w-0 flex-1">{rule.label}</span>
      <span className="text-muted-foreground">{scopeLabel(rule.scope)}</span>
      {rule.expiresMs && (
        <span className="text-muted-foreground text-xs">
          until {new Date(rule.expiresMs).toLocaleDateString()}
        </span>
      )}
      <span className="w-24 text-right text-muted-foreground text-xs">
        {rule.source}
      </span>
      <Button
        size="icon-sm"
        variant="ghost"
        aria-label="Revoke"
        onClick={onRevoke}
      >
        <Trash2 />
      </Button>
    </div>
  )
}

function NewRule({ kinds }: { kinds: { kind: string; label: string }[] }) {
  const save = useSaveRule()
  const [site, setSite] = useState('')
  const [action, setAction] = useState('any')
  const [effect, setEffect] = useState<Effect>('never')
  const [until, setUntil] = useState('')
  const kindLabel = kinds.find((k) => k.kind === action)?.label ?? 'Anything'
  return (
    <form
      className="flex flex-wrap items-end gap-2 rounded-xl border bg-muted/30 p-3"
      onSubmit={(event) => {
        event.preventDefault()
        const where = site.trim()
        save.mutate({
          id: '',
          scope: where ? { type: 'site', site: where } : { type: 'all' },
          action,
          effect,
          label: `${kindLabel} on ${where || 'all sites'}: ${EFFECT_LABEL[effect].toLowerCase()}`,
          source: 'person',
          createdMs: 0,
          expiresMs: until ? new Date(until).getTime() : undefined,
        })
        setSite('')
      }}
    >
      <label htmlFor="rule-site" className="grid gap-1 text-xs">
        Site (empty for all)
        <Input
          id="rule-site"
          value={site}
          onChange={(e) => setSite(e.target.value)}
          placeholder="mybank.com"
        />
      </label>
      <label className="grid gap-1 text-xs">
        Action
        <select
          className="h-9 rounded-md border bg-background px-2 text-sm"
          value={action}
          onChange={(e) => setAction(e.target.value)}
        >
          <option value="any">Anything</option>
          {kinds.map((k) => (
            <option key={k.kind} value={k.kind}>
              {k.label}
            </option>
          ))}
        </select>
      </label>
      <label className="grid gap-1 text-xs">
        Rule
        <select
          className="h-9 rounded-md border bg-background px-2 text-sm"
          value={effect}
          onChange={(e) => setEffect(e.target.value as Effect)}
        >
          <option value="allow">Allowed</option>
          <option value="ask">Ask me first</option>
          <option value="never">Never</option>
        </select>
      </label>
      <label htmlFor="rule-until" className="grid gap-1 text-xs">
        Until (optional)
        <Input
          id="rule-until"
          type="date"
          value={until}
          onChange={(e) => setUntil(e.target.value)}
        />
      </label>
      <Button type="submit">Add rule</Button>
    </form>
  )
}
