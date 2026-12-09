/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * The Vault: everything an agent may need about the person, filled as agents go instead of
 * typed up front. Agents save plain facts they come across (an address on an account page,
 * jobs from a CV) with `juno_profile learn`; each lands in "New in your vault" with where it came
 * from and an Undo. Answers to form questions are saved the first time the person gives them.
 * Every field keeps a sharing scope. Logins and cards are listed from the browser's own stores,
 * which keep the passwords and card numbers: this page never shows either. Stored encrypted on
 * this computer by claw-server.
 */

import {
  CreditCard,
  FileUser,
  KeyRound,
  Plus,
  Sparkles,
  Trash2,
  Undo2,
} from 'lucide-react'
import { type ReactNode, useEffect, useState } from 'react'
import { Link } from 'react-router'
import { Page } from '@/components/layout/Page'
import { PageHeader } from '@/components/layout/PageHeader'
import { Button, buttonVariants } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import {
  useAccounts,
  useLearnedAction,
  useSaveVault,
  useVault,
  useWallet,
} from '@/modules/handsoff/handsoff.api'
import { ago } from '@/modules/handsoff/handsoff.helpers'
import type { Sharing, Vault } from '@/modules/handsoff/handsoff.types'
import { AgentNotes } from './AgentNotes'

const CHAT_URL = 'http://127.0.0.1:9211'

/** The usual details: suggested when adding one, and shown in this order once filled. */
const FIELDS: [string, string][] = [
  ['fullName', 'Full name'],
  ['preferredName', 'Preferred name'],
  ['email', 'Email'],
  ['phone', 'Phone'],
  ['location', 'Location'],
  ['address', 'Address'],
  ['linkedin', 'LinkedIn'],
  ['github', 'GitHub'],
  ['portfolio', 'Portfolio'],
  ['rightToWork', 'Right to work'],
  ['noticePeriod', 'Notice period'],
  ['salaryExpectation', 'Salary expectation'],
]

/** Never filled by agents and never shown as fields. */
const HIDDEN = new Set(['dateOfBirth', 'nationalId'])

const SHARING_LABEL: Record<Sharing, string> = {
  free: 'Share freely',
  per_site: 'Ask once per site',
  ask: 'Always ask',
  never: 'Never share',
}

/** "homeAddress" -> "Home address", for details an agent added. */
export function labelOf(key: string): string {
  const known = FIELDS.find(([field]) => field === key)
  if (known) return known[1]
  const words = key
    .replace(/([A-Z])/g, ' $1')
    .toLowerCase()
    .trim()
  return words.charAt(0).toUpperCase() + words.slice(1)
}

/** "Home address" -> "homeAddress", the key a detail the person adds is saved under. */
export function keyOf(label: string): string {
  return label
    .split(/[^A-Za-z0-9]+/)
    .filter(Boolean)
    .map((w) => w.toLowerCase())
    .map((w, i) => (i === 0 ? w : w.charAt(0).toUpperCase() + w.slice(1)))
    .join('')
}

const FILL_FROM_CV =
  'Read my CV from my Vault (juno_profile get cvs) and save what it says about me to my Vault with juno_profile learn, from "your CV": my contact details, each job, each school or course, and my skills. Don\'t open any websites. Then tell me in one line what you saved.'

export function VaultPage() {
  const vault = useVault()
  const save = useSaveVault()
  const learned = useLearnedAction()
  const [draft, setDraft] = useState<Vault | null>(null)
  const [dirty, setDirty] = useState(false)
  const [asked, setAsked] = useState(false)
  const [adding, setAdding] = useState(false)
  const [addingCv, setAddingCv] = useState(false)

  // Agents save while the page is open: follow the server unless the person is mid-edit.
  useEffect(() => {
    if (vault.data && !dirty) setDraft(vault.data)
  }, [vault.data, dirty])

  if (!draft)
    return (
      <Page>
        <PageHeader title="Vault" />
      </Page>
    )

  const edit = (next: Vault) => {
    setDraft(next)
    setDirty(true)
  }
  const setField = (key: string, value: string) =>
    edit({
      ...draft,
      profile: {
        ...draft.profile,
        fields: { ...draft.profile.fields, [key]: value },
      },
    })
  const removeField = (key: string) => {
    const { [key]: _value, ...fields } = draft.profile.fields
    edit({ ...draft, profile: { ...draft.profile, fields } })
  }
  const setScope = (key: string, value: Sharing) =>
    edit({ ...draft, scopes: { ...draft.scopes, [key]: value } })
  const onSave = () => save.mutate(draft, { onSuccess: () => setDirty(false) })
  const setCv = (change: { path?: string; text?: string }) => {
    const cv = draft.profile.cvs[0]
    edit({
      ...draft,
      profile: {
        ...draft.profile,
        cvs: [
          {
            name: cv?.name || 'Main CV',
            path: change.path ?? cv?.path ?? '',
            text: change.text ?? cv?.text ?? '',
          },
        ],
      },
    })
  }

  const recent = vault.data?.recent ?? []
  const cvText = draft.profile.cvs[0]?.text.trim() ?? ''
  const extra = Object.keys(draft.profile.fields).filter(
    (key) => !FIELDS.some(([field]) => field === key) && !HIDDEN.has(key),
  )
  // Only what the vault holds, the usual details first.
  const rows: [string, string][] = [
    ...FIELDS.filter(([key]) => key in draft.profile.fields),
    ...extra.map((key): [string, string] => [key, labelOf(key)]),
  ]
  const answers = Object.entries(draft.answers)
  const { workHistory, education, skills } = draft.profile
  const hasWork =
    !!cvText ||
    workHistory.length > 0 ||
    education.length > 0 ||
    skills.length > 0
  const empty =
    rows.length === 0 && answers.length === 0 && !hasWork && recent.length === 0
  const cv = draft.profile.cvs[0]

  const fillFromCv = async () => {
    if (dirty) save.mutate(draft, { onSuccess: () => setDirty(false) })
    await fetch(`${CHAT_URL}/chat/prompt`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ text: FILL_FROM_CV }),
    }).catch(() => undefined)
    setAsked(true)
  }

  return (
    <Page>
      <PageHeader
        title="Vault"
        back={{ to: '/', label: 'Home' }}
        lede="Everything your agents may need about you. It fills itself: agents save what they learn as they work, and you can undo anything. Encrypted on this computer."
        actions={
          <Button onClick={onSave} disabled={!dirty || save.isPending}>
            {dirty ? 'Save changes' : 'Saved'}
          </Button>
        }
      />

      {recent.length > 0 && (
        <Section
          title="New in your vault"
          icon={<Sparkles className="size-4" />}
          hint="Saved by your agents. Keep it, or undo it if it's wrong."
        >
          <div className="divide-y rounded-xl border">
            {recent.map((item) => (
              <div
                key={item.id}
                className="flex flex-wrap items-center gap-3 px-4 py-2 text-sm"
              >
                <div className="min-w-0 flex-1">
                  <div>
                    <span className="text-muted-foreground">{item.label}:</span>{' '}
                    {item.value}
                  </div>
                  <div className="text-muted-foreground text-xs">
                    From {item.source.from} · {item.source.agent} ·{' '}
                    {ago(item.source.atMs)}
                    {item.previous ? ` · was "${item.previous}"` : ''}
                  </div>
                </div>
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() =>
                    learned.mutate({ id: item.id, action: 'keep' })
                  }
                >
                  Keep
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() =>
                    learned.mutate({ id: item.id, action: 'undo' })
                  }
                >
                  <Undo2 /> Undo
                </Button>
              </div>
            ))}
          </div>
        </Section>
      )}

      <div className="mt-2 flex flex-wrap gap-2">
        <Button variant="outline" size="sm" onClick={() => setAdding(true)}>
          <Plus /> Add a detail
        </Button>
        <Button variant="outline" size="sm" onClick={() => setAddingCv(true)}>
          <FileUser /> Add your CV
        </Button>
        <Link
          to="/spending"
          className={buttonVariants({ variant: 'outline', size: 'sm' })}
        >
          <CreditCard /> Add a card
        </Link>
      </div>

      {adding && (
        <div className="mt-4">
          <AddDetail
            onAdd={(key, value) => {
              setField(key, value)
              setAdding(false)
            }}
            onCancel={() => setAdding(false)}
          />
        </div>
      )}

      {empty && !adding && !addingCv && (
        <p className="mt-8 rounded-xl border border-dashed p-6 text-center text-muted-foreground text-sm">
          Your vault is empty. As your agents work, they save what they learn
          about you here, and you can undo anything. You can also add things
          yourself.
        </p>
      )}

      {rows.length > 0 && (
        <Section
          title="About you"
          hint="Each detail says who may get it. Agents ask you before sharing anything not set to share freely."
        >
          <div className="grid gap-2">
            {rows.map(([key, label]) => (
              <FieldRow
                key={key}
                id={key}
                label={label}
                value={draft.profile.fields[key] ?? ''}
                sharing={draft.scopes[key] ?? 'ask'}
                from={draft.sources?.[key]?.from}
                onValue={(value) => setField(key, value)}
                onSharing={(value) => setScope(key, value)}
                onRemove={() => removeField(key)}
              />
            ))}
          </div>
        </Section>
      )}

      {answers.length > 0 && (
        <Section
          title="Answers"
          hint="Your answers to form questions. Agents reuse them instead of asking again."
        >
          <div className="divide-y rounded-xl border">
            {answers.map(([key, answer]) => (
              <div
                key={key}
                className="flex items-center gap-3 px-4 py-2 text-sm"
              >
                <span className="min-w-0 flex-1">{answer.question}</span>
                <Input
                  className="max-w-xs"
                  value={answer.answer}
                  onChange={(e) =>
                    edit({
                      ...draft,
                      answers: {
                        ...draft.answers,
                        [key]: { ...answer, answer: e.target.value },
                      },
                    })
                  }
                />
                <span className="w-16 text-muted-foreground text-xs">
                  used {answer.used}×
                </span>
                <Button
                  size="icon-sm"
                  variant="ghost"
                  aria-label="Forget"
                  onClick={() => {
                    const { [key]: _gone, ...rest } = draft.answers
                    edit({ ...draft, answers: rest })
                  }}
                >
                  <Trash2 />
                </Button>
              </div>
            ))}
          </div>
        </Section>
      )}

      {(hasWork || addingCv) && (
        <Section
          title="Work and education"
          icon={<FileUser className="size-4" />}
          hint="Paste your CV once and let your agent fill in the rest."
        >
          <div className="grid gap-3">
            <Textarea
              rows={5}
              value={cv?.text ?? ''}
              onChange={(e) => setCv({ text: e.target.value })}
              placeholder="Paste your CV's text here"
              aria-label="CV text"
            />
            <div className="flex flex-wrap items-center gap-3">
              <Button
                variant="outline"
                disabled={!cv?.text.trim()}
                onClick={fillFromCv}
              >
                <Sparkles /> Fill in from my CV
              </Button>
              <span className="text-muted-foreground text-xs">
                {asked
                  ? 'Asked your agent in the chat. What it saves shows under "New in your vault".'
                  : 'Your agent reads it and saves your jobs, schools and skills here.'}
              </span>
            </div>
            <Input
              value={cv?.path ?? ''}
              onChange={(e) => setCv({ path: e.target.value })}
              placeholder="CV file on this computer, for uploads you approve (optional)"
              aria-label="CV file"
            />
            {workHistory.length > 0 && (
              <List
                items={workHistory.map(
                  (job) =>
                    `${job.title} at ${job.company}${job.start ? ` (${job.start}${job.end ? ` to ${job.end}` : ''})` : ''}`,
                )}
                onRemove={(at) =>
                  edit({
                    ...draft,
                    profile: {
                      ...draft.profile,
                      workHistory: workHistory.filter((_, i) => i !== at),
                    },
                  })
                }
              />
            )}
            {education.length > 0 && (
              <List
                items={education.map((school) =>
                  [school.qualification, school.field, school.school]
                    .filter(Boolean)
                    .join(', '),
                )}
                onRemove={(at) =>
                  edit({
                    ...draft,
                    profile: {
                      ...draft.profile,
                      education: education.filter((_, i) => i !== at),
                    },
                  })
                }
              />
            )}
            {skills.length > 0 && (
              <Input
                value={skills.join(', ')}
                onChange={(e) =>
                  edit({
                    ...draft,
                    profile: {
                      ...draft.profile,
                      skills: e.target.value
                        .split(',')
                        .map((s) => s.trim())
                        .filter(Boolean),
                    },
                  })
                }
                aria-label="Skills"
              />
            )}
          </div>
        </Section>
      )}

      <Logins />
      <Cards />
      <AgentNotes />
    </Page>
  )
}

function Section({
  title,
  hint,
  icon,
  children,
}: {
  title: string
  hint?: string
  icon?: ReactNode
  children: ReactNode
}) {
  return (
    <section aria-label={title} className="mt-8 first:mt-2">
      <h2 className="flex items-center gap-2 font-semibold">
        {icon}
        {title}
      </h2>
      {hint && <p className="mb-3 text-muted-foreground text-sm">{hint}</p>}
      {children}
    </section>
  )
}

function FieldRow({
  id,
  label,
  value,
  sharing,
  from,
  onValue,
  onSharing,
  onRemove,
}: {
  id: string
  label: string
  value: string
  sharing: Sharing
  from?: string
  onValue: (value: string) => void
  onSharing: (value: Sharing) => void
  onRemove: () => void
}) {
  return (
    <div className="grid grid-cols-[10rem_1fr_11rem_2rem] items-center gap-2">
      <label htmlFor={`f-${id}`} className="text-sm">
        {label}
        {from && (
          <span className="block text-muted-foreground text-xs">
            from {from}
          </span>
        )}
      </label>
      <Input
        id={`f-${id}`}
        value={value}
        onChange={(e) => onValue(e.target.value)}
      />
      <select
        className="h-9 rounded-md border bg-background px-2 text-sm"
        value={sharing}
        onChange={(e) => onSharing(e.target.value as Sharing)}
        aria-label={`${label} sharing`}
      >
        {(Object.keys(SHARING_LABEL) as Sharing[]).map((s) => (
          <option key={s} value={s}>
            {SHARING_LABEL[s]}
          </option>
        ))}
      </select>
      <Button
        size="icon-sm"
        variant="ghost"
        aria-label={`Delete ${label}`}
        onClick={onRemove}
      >
        <Trash2 />
      </Button>
    </div>
  )
}

function AddDetail({
  onAdd,
  onCancel,
}: {
  onAdd: (key: string, value: string) => void
  onCancel: () => void
}) {
  const [label, setLabel] = useState('')
  const [value, setValue] = useState('')
  const known = FIELDS.find(
    ([, name]) => name.toLowerCase() === label.trim().toLowerCase(),
  )
  const key = known ? known[0] : keyOf(label)
  return (
    <div className="grid grid-cols-[10rem_1fr_auto_auto] items-center gap-2">
      <Input
        autoFocus
        list="vault-details"
        value={label}
        onChange={(e) => setLabel(e.target.value)}
        placeholder="What, e.g. Phone"
        aria-label="New detail name"
      />
      <datalist id="vault-details">
        {FIELDS.map(([field, name]) => (
          <option key={field} value={name} />
        ))}
      </datalist>
      <Input
        value={value}
        onChange={(e) => setValue(e.target.value)}
        placeholder="Its value"
        aria-label="New detail value"
      />
      <Button
        disabled={!key || !value.trim()}
        onClick={() => onAdd(key, value.trim())}
      >
        Add
      </Button>
      <Button variant="ghost" onClick={onCancel}>
        Cancel
      </Button>
    </div>
  )
}

function List({
  items,
  onRemove,
}: {
  items: string[]
  onRemove: (at: number) => void
}) {
  return (
    <div className="divide-y rounded-xl border">
      {items.map((item, at) => (
        <div
          // biome-ignore lint/suspicious/noArrayIndexKey: two jobs can read the same, and the list only changes by removing rows
          key={`${at}-${item}`}
          className="flex items-center gap-3 px-4 py-2 text-sm"
        >
          <span className="min-w-0 flex-1">{item}</span>
          <Button
            size="icon-sm"
            variant="ghost"
            aria-label="Remove"
            onClick={() => onRemove(at)}
          >
            <Trash2 />
          </Button>
        </div>
      ))}
    </div>
  )
}

/** Accounts agents made for the person. Passwords stay in the browser's password store. */
function Logins() {
  const accounts = useAccounts()
  const list = (accounts.data?.accounts ?? []).filter(
    (account) => account.status !== 'closed' && account.status !== 'abandoned',
  )
  if (list.length === 0) return null
  return (
    <Section
      title="Logins"
      icon={<KeyRound className="size-4" />}
      hint="Accounts your agents made for you. Passwords are kept in the browser's password store; no agent ever sees one."
    >
      <div className="divide-y rounded-xl border">
        {list.map((account) => (
          <div
            key={account.id}
            className="flex items-center gap-3 px-4 py-2 text-sm"
          >
            <span className="min-w-0 flex-1">
              {account.site}{' '}
              <span className="text-muted-foreground">· {account.login}</span>
            </span>
            {account.passwordRef && (
              <span className="text-muted-foreground text-xs">
                Password saved in browser
              </span>
            )}
          </div>
        ))}
      </div>
      <Link
        to="/accounts"
        className={buttonVariants({
          variant: 'link',
          size: 'sm',
          className: 'mt-1 px-0',
        })}
      >
        Manage logins and sign-up limits
      </Link>
    </Section>
  )
}

/** Saved cards, by type and last four digits. The numbers stay in the browser's card store. */
function Cards() {
  const wallet = useWallet()
  const cards = wallet.data?.cards ?? []
  if (cards.length === 0) return null
  return (
    <Section
      title="Cards"
      icon={<CreditCard className="size-4" />}
      hint="Kept in the browser's encrypted card store. Agents can pay only with your OK, and never see the number."
    >
      <div className="divide-y rounded-xl border">
        {cards.map((card) => (
          <div
            key={card.cardId}
            className="flex items-center gap-3 px-4 py-2 text-sm"
          >
            <span className="min-w-0 flex-1">
              {card.nickname || card.network} ·· {card.lastFour}
            </span>
            <span className="text-muted-foreground text-xs">
              {card.expired
                ? 'Expired'
                : `Expires ${String(card.expiryMonth).padStart(2, '0')}/${card.expiryYear}`}
            </span>
          </div>
        ))}
      </div>
      <Link
        to="/spending"
        className={buttonVariants({
          variant: 'link',
          size: 'sm',
          className: 'mt-1 px-0',
        })}
      >
        Add a card or set spending limits
      </Link>
    </Section>
  )
}
