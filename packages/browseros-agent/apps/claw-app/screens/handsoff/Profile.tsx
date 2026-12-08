/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * The person's profile and answer bank: the only source agents may fill facts from. Each field
 * has a sharing scope (share freely, ask once per site, always ask, never share). Stored
 * encrypted on this computer by claw-server; nothing here is sent anywhere else.
 */

import { Trash2 } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Page } from '@/components/layout/Page'
import { PageHeader } from '@/components/layout/PageHeader'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { useSaveVault, useVault } from '@/modules/handsoff/handsoff.api'
import type { Sharing, Vault } from '@/modules/handsoff/handsoff.types'
import { AgentNotes } from './AgentNotes'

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

const SHARING_LABEL: Record<Sharing, string> = {
  free: 'Share freely',
  per_site: 'Ask once per site',
  ask: 'Always ask',
  never: 'Never share',
}

export function Profile() {
  const vault = useVault()
  const save = useSaveVault()
  const [draft, setDraft] = useState<Vault | null>(null)
  const [history, setHistory] = useState('')
  const [education, setEducation] = useState('')
  useEffect(() => {
    if (vault.data && !draft) {
      setDraft(vault.data)
      setHistory(JSON.stringify(vault.data.profile.workHistory, null, 2))
      setEducation(JSON.stringify(vault.data.profile.education, null, 2))
    }
  }, [vault.data, draft])
  if (!draft)
    return (
      <Page>
        <PageHeader title="Profile" />
      </Page>
    )

  const setField = (key: string, value: string) =>
    setDraft({
      ...draft,
      profile: {
        ...draft.profile,
        fields: { ...draft.profile.fields, [key]: value },
      },
    })
  const setScope = (key: string, value: Sharing) =>
    setDraft({ ...draft, scopes: { ...draft.scopes, [key]: value } })

  const onSave = () => {
    let workHistory = draft.profile.workHistory
    let edu = draft.profile.education
    try {
      workHistory = JSON.parse(history || '[]')
      edu = JSON.parse(education || '[]')
    } catch {
      return
    }
    save.mutate({
      ...draft,
      profile: { ...draft.profile, workHistory, education: edu },
    })
  }

  return (
    <Page>
      <PageHeader
        title="Profile and answers"
        back={{ to: '/', label: 'Home' }}
        lede="Agents fill forms only from here. Encrypted on this computer."
        actions={
          <Button onClick={onSave} disabled={save.isPending}>
            Save
          </Button>
        }
      />
      <section className="grid gap-2">
        {FIELDS.map(([key, label]) => (
          <div
            key={key}
            className="grid grid-cols-[10rem_1fr_11rem] items-center gap-2"
          >
            <label htmlFor={`f-${key}`} className="text-sm">
              {label}
            </label>
            <Input
              id={`f-${key}`}
              value={draft.profile.fields[key] ?? ''}
              onChange={(e) => setField(key, e.target.value)}
            />
            <select
              className="h-9 rounded-md border bg-background px-2 text-sm"
              value={draft.scopes[key] ?? 'ask'}
              onChange={(e) => setScope(key, e.target.value as Sharing)}
              aria-label={`${label} sharing`}
            >
              {(Object.keys(SHARING_LABEL) as Sharing[]).map((s) => (
                <option key={s} value={s}>
                  {SHARING_LABEL[s]}
                </option>
              ))}
            </select>
          </div>
        ))}
      </section>
      <section className="mt-6 grid gap-2">
        <h2 className="font-semibold">Skills</h2>
        <Input
          value={draft.profile.skills.join(', ')}
          onChange={(e) =>
            setDraft({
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
          placeholder="SQL, product discovery, Python"
        />
      </section>
      <section className="mt-6 grid gap-2">
        <h2 className="font-semibold">CV</h2>
        <Input
          value={draft.profile.cvs[0]?.path ?? ''}
          onChange={(e) =>
            setDraft({
              ...draft,
              profile: {
                ...draft.profile,
                cvs: [
                  {
                    name: 'Main CV',
                    path: e.target.value,
                    text: draft.profile.cvs[0]?.text ?? '',
                  },
                ],
              },
            })
          }
          placeholder="Path to your CV file, for uploads you approve"
        />
        <Textarea
          rows={6}
          value={draft.profile.cvs[0]?.text ?? ''}
          onChange={(e) =>
            setDraft({
              ...draft,
              profile: {
                ...draft.profile,
                cvs: [
                  {
                    name: 'Main CV',
                    path: draft.profile.cvs[0]?.path ?? '',
                    text: e.target.value,
                  },
                ],
              },
            })
          }
          placeholder="Paste your CV's text: agents tailor from this and nothing else"
        />
      </section>
      <section className="mt-6 grid gap-2 md:grid-cols-2">
        <label htmlFor="work-history" className="grid gap-1">
          <span className="font-semibold">Work history (JSON)</span>
          <Textarea
            id="work-history"
            rows={8}
            className="font-mono text-xs"
            value={history}
            onChange={(e) => setHistory(e.target.value)}
          />
        </label>
        <label htmlFor="education" className="grid gap-1">
          <span className="font-semibold">Education (JSON)</span>
          <Textarea
            id="education"
            rows={8}
            className="font-mono text-xs"
            value={education}
            onChange={(e) => setEducation(e.target.value)}
          />
        </label>
      </section>
      <section className="mt-6">
        <h2 className="mb-2 font-semibold">Answer bank</h2>
        <div className="divide-y rounded-xl border">
          {Object.entries(draft.answers).length === 0 && (
            <p className="p-4 text-muted-foreground text-sm">
              Answers you give in the Allow inbox appear here and are reused.
            </p>
          )}
          {Object.entries(draft.answers).map(([key, answer]) => (
            <div
              key={key}
              className="flex items-center gap-3 px-4 py-2 text-sm"
            >
              <span className="min-w-0 flex-1">{answer.question}</span>
              <Input
                className="max-w-xs"
                value={answer.answer}
                onChange={(e) =>
                  setDraft({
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
                  setDraft({ ...draft, answers: rest })
                }}
              >
                <Trash2 />
              </Button>
            </div>
          ))}
        </div>
      </section>
      <AgentNotes />
    </Page>
  )
}
