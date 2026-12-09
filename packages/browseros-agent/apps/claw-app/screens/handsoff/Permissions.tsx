/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * The permission ledger: every standing rule and remembered grant, grouped by scope from the
 * widest to the narrowest (everyone, one agent, one site, one errand), each revocable in one
 * click, plus a form for new rules and the consent audit. A narrower scope wins over a wider one,
 * except that "Never" wins everywhere. The browser enforces these rules; agents cannot change
 * them. Opened from the Agents page with ?agent=, it shows and adds that agent's rules.
 */

import { Trash2 } from 'lucide-react'
import { useState } from 'react'
import { useSearchParams } from 'react-router'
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
  useSettingChanges,
  useUndoSetting,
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

/** Scopes from the widest to the narrowest; the narrowest that matches decides. */
const SCOPE_GROUPS: {
  type: Rule['scope']['type']
  label: string
  lede: string
}[] = [
  { type: 'all', label: 'Everyone', lede: 'Every agent, on every site.' },
  { type: 'agent', label: 'One agent', lede: 'An agent and its sub-agents.' },
  { type: 'site', label: 'One site', lede: 'Any agent, on that site.' },
  { type: 'errand', label: 'One errand', lede: 'Ends with the errand.' },
]

export function Permissions() {
  const rules = useRules()
  const audit = useConsentAudit(100)
  const revoke = useRevokeRule()
  const save = useSaveRule()
  const [params] = useSearchParams()
  const agent = params.get('agent')
  const sorted = sortRules(rules.data?.rules ?? []).filter(
    (rule) =>
      !agent ||
      (rule.scope.type === 'agent' &&
        rule.scope.agent.toLowerCase() === agent.toLowerCase()),
  )
  const groups = SCOPE_GROUPS.map((group) => ({
    ...group,
    rules: sorted.filter((rule) => rule.scope.type === group.type),
  })).filter((group) => group.rules.length > 0)
  return (
    <Page>
      <PageHeader
        title={agent ? `Permissions for ${agent}` : 'Permissions'}
        back={agent ? { to: '/agents', label: 'Agents' } : undefined}
        lede="What agents may do without asking, must ask about, or may never do. A narrower scope wins, except Never, which wins everywhere. The browser enforces these; agents can't get around them."
      />
      <NewRule kinds={rules.data?.kinds ?? []} agent={agent} />
      {groups.map((group) => (
        <section key={group.type} aria-label={group.label} className="mt-6">
          <h2 className="font-semibold">{group.label}</h2>
          <p className="mb-2 text-muted-foreground text-sm">{group.lede}</p>
          <div className="divide-y rounded-xl border">
            {group.rules.map((rule) => (
              <RuleRow
                key={rule.id}
                rule={rule}
                onRevoke={() => revoke.mutate(rule.id)}
                onChange={(effect) => save.mutate(withEffect(rule, effect))}
              />
            ))}
          </div>
        </section>
      ))}
      <SettingChanges />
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

/** Changes agents asked for and the person approved, with one-tap undo. */
function SettingChanges() {
  const changes = useSettingChanges()
  const undo = useUndoSetting()
  const list = changes.data?.changes ?? []
  if (list.length === 0) return null
  return (
    <section aria-label="Changes agents asked for" className="mt-8">
      <h2 className="font-semibold">Changes agents asked for</h2>
      <p className="mb-2 text-muted-foreground text-sm">
        Agents can't change settings themselves. These are the ones you
        approved; undo puts the old value back.
      </p>
      <ul className="divide-y rounded-xl border">
        {list.map((change) => (
          <li key={change.id} className="flex flex-wrap items-center gap-3 p-3">
            <div className="min-w-0 flex-1">
              <p className="font-medium">{change.setting}</p>
              <p className="text-muted-foreground text-sm">
                {change.from} → {change.to} · asked by {change.agent},{' '}
                {ago(change.atMs)}
                {change.why ? ` · "${change.why}"` : ''}
              </p>
            </div>
            {change.undone ? (
              <span className="text-muted-foreground text-sm">Undone</span>
            ) : (
              <Button
                size="sm"
                variant="outline"
                disabled={undo.isPending}
                onClick={() => undo.mutate(change.id)}
              >
                Undo
              </Button>
            )}
          </li>
        ))}
      </ul>
    </section>
  )
}

/** The same rule with another effect, its label's ending to match: "Read pages: allowed". */
export function withEffect(rule: Rule, effect: Effect): Rule {
  const at = rule.label.lastIndexOf(': ')
  const what = at === -1 ? rule.label : rule.label.slice(0, at)
  return {
    ...rule,
    effect,
    label: `${what}: ${EFFECT_LABEL[effect].toLowerCase()}`,
    source: 'person',
  }
}

function RuleRow({
  rule,
  onRevoke,
  onChange,
}: {
  rule: Rule
  onRevoke: () => void
  onChange: (effect: Effect) => void
}) {
  return (
    <div className="flex flex-wrap items-center gap-3 px-4 py-2.5 text-sm">
      <select
        className={cn(
          'h-8 w-32 shrink-0 rounded-md border bg-background px-2 font-semibold',
          EFFECT_TONE[rule.effect],
        )}
        value={rule.effect}
        onChange={(e) => onChange(e.target.value as Effect)}
        aria-label={`Change: ${rule.label}`}
      >
        {(Object.keys(EFFECT_LABEL) as Effect[]).map((effect) => (
          <option key={effect} value={effect}>
            {EFFECT_LABEL[effect]}
          </option>
        ))}
      </select>
      <span className="min-w-0 flex-1">{rule.label}</span>
      <span className="text-muted-foreground">{scopeLabel(rule.scope)}</span>
      {rule.expiresMs && (
        <span className="text-muted-foreground text-xs">
          until {new Date(rule.expiresMs).toLocaleDateString()}
        </span>
      )}
      <span className="w-24 text-right text-muted-foreground text-xs">
        {rule.source === 'person' ? 'set by you' : rule.source}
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

function NewRule({
  kinds,
  agent,
}: {
  kinds: { kind: string; label: string }[]
  agent: string | null
}) {
  const save = useSaveRule()
  const [who, setWho] = useState(agent ?? '')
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
        const by = who.trim()
        // A site and an agent together: the site is the narrower scope, so it is the rule's.
        save.mutate({
          id: '',
          scope: where
            ? { type: 'site', site: where }
            : by
              ? { type: 'agent', agent: by }
              : { type: 'all' },
          action,
          effect,
          label: `${kindLabel}${by && !where ? ` by ${by}` : ''} on ${where || 'all sites'}: ${EFFECT_LABEL[effect].toLowerCase()}`,
          source: 'person',
          createdMs: 0,
          expiresMs: until ? new Date(until).getTime() : undefined,
        })
        setSite('')
      }}
    >
      <label htmlFor="rule-agent" className="grid gap-1 text-xs">
        Agent (empty for everyone)
        <Input
          id="rule-agent"
          value={who}
          onChange={(e) => setWho(e.target.value)}
          placeholder="Claude"
        />
      </label>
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
