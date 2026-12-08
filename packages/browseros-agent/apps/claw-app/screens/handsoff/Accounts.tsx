/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * The account registry: every account an agent created for the person, with the login it used,
 * why it was made, what was shared and where it stands. From here the person asks an agent to
 * clean an account up (unsubscribe, cancel, delete, retire the alias) and sets the sign-up
 * guardrails: how many new accounts a day, how many per site, and where email aliases come from.
 * Passwords never appear here; they live in the browser's own password store.
 */

import { useEffect, useState } from 'react'
import { Page } from '@/components/layout/Page'
import { PageHeader } from '@/components/layout/PageHeader'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { cn } from '@/lib/utils'
import {
  useAccounts,
  useChangeAccount,
  useSaveAccountSettings,
} from '@/modules/handsoff/handsoff.api'
import {
  ACCOUNT_REQUEST_LABEL,
  ACCOUNT_STATUS_LABEL,
  ago,
  signupsLeftToday,
  sortAccounts,
} from '@/modules/handsoff/handsoff.helpers'
import type {
  Account,
  AccountRequest,
  AccountSettings,
  AccountStatus,
  AliasSetting,
} from '@/modules/handsoff/handsoff.types'

const STATUS_TONE: Record<AccountStatus, string> = {
  creating: 'text-sky-700 dark:text-sky-300',
  active: 'text-emerald-700 dark:text-emerald-300',
  unsubscribed: 'text-muted-foreground',
  closure_requested: 'text-amber-700 dark:text-amber-300',
  closed: 'text-muted-foreground',
  abandoned: 'text-muted-foreground',
}

const METHOD_LABEL: Record<Account['method'], string> = {
  email: 'Email and saved password',
  google: 'Sign in with Google',
  apple: 'Sign in with Apple',
  passkey: 'Passkey',
}

export function Accounts() {
  const registry = useAccounts()
  const accounts = sortAccounts(registry.data?.accounts ?? [])
  const settings = registry.data?.settings
  const left = settings
    ? signupsLeftToday(accounts, settings.caps.perDay)
    : undefined
  return (
    <Page>
      <PageHeader
        title="Accounts"
        back={{ to: '/', label: 'Mission control' }}
        lede="Every account an agent made for you, and why. Each one was approved by you first. Passwords stay in your browser's password store."
      />
      {settings && <SignupSettings settings={settings} left={left ?? 0} />}
      <section aria-label="Accounts" className="mt-6">
        <h2 className="mb-2 font-semibold">
          {accounts.length === 1 ? '1 account' : `${accounts.length} accounts`}
        </h2>
        {accounts.length === 0 ? (
          <p className="rounded-xl border p-4 text-muted-foreground text-sm">
            No accounts yet. When an agent needs one, you'll get a sign-up card
            in the Allow inbox first.
          </p>
        ) : (
          <div className="divide-y rounded-xl border">
            {accounts.map((account) => (
              <AccountRow key={account.id} account={account} />
            ))}
          </div>
        )}
      </section>
    </Page>
  )
}

function AccountRow({ account }: { account: Account }) {
  const change = useChangeAccount()
  const [open, setOpen] = useState(false)
  const ask = (request: AccountRequest | null) =>
    change.mutate({ id: account.id, request })
  const gone = account.status === 'closed' || account.status === 'abandoned'
  return (
    <div className="px-4 py-3 text-sm">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <span className="font-semibold">{account.site}</span>
        <span className={cn('font-medium', STATUS_TONE[account.status])}>
          {ACCOUNT_STATUS_LABEL[account.status]}
        </span>
        {account.request && (
          <span className="rounded-full bg-amber-100 px-2 py-0.5 text-amber-900 text-xs dark:bg-amber-900/40 dark:text-amber-100">
            Asked: {ACCOUNT_REQUEST_LABEL[account.request]}
          </span>
        )}
        <span className="ml-auto text-muted-foreground text-xs">
          {ago(account.createdMs)} by {account.createdBy}
        </span>
      </div>
      <div className="mt-1 flex flex-wrap gap-x-4 text-muted-foreground">
        <span>{account.login}</span>
        <span>{METHOD_LABEL[account.method]}</span>
        {account.passwordRef && <span>Password in browser</span>}
      </div>
      <p className="mt-1">Why: {account.why}</p>
      {account.shared.length > 0 && (
        <p className="text-muted-foreground">
          Shared: {account.shared.join(', ')}
        </p>
      )}
      <div className="mt-2 flex flex-wrap gap-2">
        {!gone &&
          !account.request &&
          (Object.keys(ACCOUNT_REQUEST_LABEL) as AccountRequest[]).map(
            (request) => (
              <Button
                key={request}
                size="sm"
                variant="outline"
                onClick={() => ask(request)}
              >
                {ACCOUNT_REQUEST_LABEL[request]}
              </Button>
            ),
          )}
        {account.request && (
          <Button size="sm" variant="outline" onClick={() => ask(null)}>
            Withdraw ask
          </Button>
        )}
        {!gone && (
          <Button
            size="sm"
            variant="ghost"
            onClick={() =>
              change.mutate({ id: account.id, status: 'closed', request: null })
            }
          >
            I closed it myself
          </Button>
        )}
        <Button size="sm" variant="ghost" onClick={() => setOpen(!open)}>
          {open ? 'Hide history' : 'History'}
        </Button>
      </div>
      {open && (
        <ol className="mt-2 grid gap-0.5 text-muted-foreground text-xs">
          {account.history.map((entry) => (
            <li key={`${entry.atMs}-${entry.note}`}>
              {new Date(entry.atMs).toLocaleString()}: {entry.note}
            </li>
          ))}
        </ol>
      )}
    </div>
  )
}

function aliasDetail(alias: AliasSetting): string {
  if (alias.provider === 'gmail_plus') return alias.base
  if (alias.provider === 'domain') return alias.domain
  return ''
}

function SignupSettings({
  settings,
  left,
}: {
  settings: AccountSettings
  left: number
}) {
  const save = useSaveAccountSettings()
  const [perDay, setPerDay] = useState(String(settings.caps.perDay))
  const [perSite, setPerSite] = useState(String(settings.caps.perSite))
  const [provider, setProvider] = useState<AliasSetting['provider']>(
    settings.alias.provider,
  )
  const [detail, setDetail] = useState(aliasDetail(settings.alias))
  useEffect(() => {
    setPerDay(String(settings.caps.perDay))
    setPerSite(String(settings.caps.perSite))
    setProvider(settings.alias.provider)
    setDetail(aliasDetail(settings.alias))
  }, [settings])
  const alias = (): AliasSetting => {
    if (provider === 'gmail_plus') return { provider, base: detail.trim() }
    if (provider === 'domain') return { provider, domain: detail.trim() }
    return { provider } as AliasSetting
  }
  return (
    <form
      className="flex flex-wrap items-end gap-3 rounded-xl border bg-muted/30 p-3"
      onSubmit={(event) => {
        event.preventDefault()
        save.mutate({
          ...settings,
          caps: {
            perDay: Math.max(0, Number(perDay) || 0),
            perSite: Math.max(1, Number(perSite) || 1),
          },
          alias: alias(),
        })
      }}
    >
      <p className="w-full text-sm">
        <span className="font-semibold">{left}</span> new{' '}
        {left === 1 ? 'account' : 'accounts'} left today. Agents always ask you
        before creating one.
      </p>
      <label htmlFor="cap-day" className="grid gap-1 text-xs">
        New accounts per day
        <Input
          id="cap-day"
          type="number"
          min={0}
          className="w-28"
          value={perDay}
          onChange={(e) => setPerDay(e.target.value)}
        />
      </label>
      <label htmlFor="cap-site" className="grid gap-1 text-xs">
        Accounts per site
        <Input
          id="cap-site"
          type="number"
          min={1}
          className="w-28"
          value={perSite}
          onChange={(e) => setPerSite(e.target.value)}
        />
      </label>
      <label htmlFor="alias-provider" className="grid gap-1 text-xs">
        Sign-up email
        <select
          id="alias-provider"
          className="h-9 rounded-md border bg-background px-2 text-sm"
          value={provider}
          onChange={(e) =>
            setProvider(e.target.value as AliasSetting['provider'])
          }
        >
          <option value="auto">Automatic (Gmail + address)</option>
          <option value="gmail_plus">Gmail + address from…</option>
          <option value="domain">My own domain</option>
          <option value="icloud">iCloud Hide My Email (I make each one)</option>
          <option value="none">My profile email as is</option>
        </select>
      </label>
      {(provider === 'gmail_plus' || provider === 'domain') && (
        <label htmlFor="alias-detail" className="grid gap-1 text-xs">
          {provider === 'domain' ? 'Domain' : 'Gmail address'}
          <Input
            id="alias-detail"
            value={detail}
            placeholder={provider === 'domain' ? 'me.dev' : 'me@gmail.com'}
            onChange={(e) => setDetail(e.target.value)}
          />
        </label>
      )}
      <Button type="submit" disabled={save.isPending}>
        Save
      </Button>
    </form>
  )
}
