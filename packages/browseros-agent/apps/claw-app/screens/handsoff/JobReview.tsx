/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * The application review card: the job on the left, exactly what will be sent on the right.
 * Answers taken from the person's profile or saved answers are marked as theirs; anything the
 * agent wrote for this role is highlighted, so a read takes seconds. One button sends it; asking
 * for changes takes a sentence and goes straight back to the agent. After submission the same
 * screen shows the submitted copy as proof.
 */

import { AlertTriangle, ExternalLink } from 'lucide-react'
import { useState } from 'react'
import { useNavigate, useParams } from 'react-router'
import { Page } from '@/components/layout/Page'
import { PageHeader } from '@/components/layout/PageHeader'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { cn } from '@/lib/utils'
import { useJobAction, useJobs } from '@/modules/handsoff/handsoff.api'
import {
  ago,
  fitTone,
  JOB_STAGE_LABEL,
} from '@/modules/handsoff/handsoff.helpers'
import type { AnswerSource, JobDraft } from '@/modules/handsoff/handsoff.types'

const SOURCE_LABEL: Record<AnswerSource, string> = {
  profile: 'From your profile',
  answer_bank: 'Your saved answer',
  drafted: 'Written for this role',
}

export function JobReview() {
  const { jobKey = '' } = useParams()
  const navigate = useNavigate()
  const pipeline = useJobs()
  const act = useJobAction()
  const [changes, setChanges] = useState('')
  const job = pipeline.data?.jobs[jobKey]
  if (!job) {
    return (
      <Page>
        <PageHeader title="Job" back={{ to: '/jobs', label: 'Jobs' }} />
        <p className="text-muted-foreground text-sm">
          {pipeline.isLoading
            ? 'Loading…'
            : 'This job is no longer in your pipeline.'}
        </p>
      </Page>
    )
  }
  const sent = job.submitted?.draft
  const draft = sent ?? job.draft
  const reviewing = job.stage === 'ready_for_review'
  return (
    <Page>
      <PageHeader
        title={`${job.title} at ${job.company}`}
        back={{ to: '/jobs', label: 'Jobs' }}
        lede={
          reviewing
            ? 'Read the highlighted parts: they were written for this role. The rest comes from your profile.'
            : JOB_STAGE_LABEL[job.stage]
        }
      />
      {reviewing && (
        <div className="sticky top-0 z-10 mb-4 flex flex-wrap items-end gap-2 rounded-xl border bg-background/95 p-3 shadow-sm backdrop-blur">
          <Button
            size="lg"
            onClick={() =>
              act.mutate(
                { jobKey: job.key, action: 'approve' },
                { onSuccess: () => navigate('/jobs') },
              )
            }
          >
            Send application
          </Button>
          <label
            htmlFor="changes"
            className="grid min-w-64 flex-1 gap-1 text-xs"
          >
            Or ask for changes
            <Input
              id="changes"
              value={changes}
              placeholder="Shorter cover note, mention my payments work…"
              onChange={(e) => setChanges(e.target.value)}
            />
          </label>
          <Button
            variant="outline"
            disabled={!changes.trim()}
            onClick={() =>
              act.mutate(
                { jobKey: job.key, action: 'request_changes', note: changes },
                { onSuccess: () => navigate('/jobs') },
              )
            }
          >
            Send back
          </Button>
          <Button
            variant="ghost"
            onClick={() =>
              act.mutate(
                { jobKey: job.key, action: 'skip' },
                { onSuccess: () => navigate('/jobs') },
              )
            }
          >
            Don't apply
          </Button>
        </div>
      )}
      {job.submitted && (
        <p className="mb-4 rounded-xl border border-emerald-300 bg-emerald-50 p-3 text-sm dark:bg-emerald-950/30">
          Sent {ago(job.submitted.atMs)}
          {job.submitted.confirmation
            ? `, confirmation ${job.submitted.confirmation}`
            : ''}
          . Below is the exact copy that went to {job.company}.
        </p>
      )}
      <div className="grid gap-4 lg:grid-cols-2">
        <section aria-label="The job" className="rounded-xl border p-4">
          <div className="mb-2 flex items-center gap-2">
            <span
              className={cn(
                'rounded-full px-2 py-0.5 font-semibold text-xs',
                fitTone(job.fit),
              )}
            >
              Fit {job.fit}
            </span>
            <span className="text-muted-foreground text-sm">
              {[job.location, job.salary].filter(Boolean).join(' · ')}
            </span>
            <Button
              size="icon-sm"
              variant="ghost"
              className="ml-auto"
              aria-label="Open posting"
              onClick={() => window.open(job.url, '_blank', 'noopener')}
            >
              <ExternalLink />
            </Button>
          </div>
          {job.flags.length > 0 && (
            <p className="mb-2 flex gap-1.5 rounded-lg bg-rose-50 p-2 text-rose-800 text-sm dark:bg-rose-950/30 dark:text-rose-200">
              <AlertTriangle className="size-4 shrink-0" aria-hidden />
              Check this posting first: {job.flags.join(', ')}.
            </p>
          )}
          {job.reasons.length > 0 && (
            <p className="mb-1 text-sm">
              <span className="font-medium">Why it fits:</span>{' '}
              {job.reasons.join('; ')}
            </p>
          )}
          {job.concerns.length > 0 && (
            <p className="mb-2 text-sm">
              <span className="font-medium">Watch out:</span>{' '}
              {job.concerns.join('; ')}
            </p>
          )}
          <div className="max-h-[60vh] overflow-y-auto whitespace-pre-wrap border-t pt-2 text-sm leading-relaxed">
            {job.description || 'No description saved.'}
          </div>
        </section>
        <section
          aria-label="Your application"
          className="rounded-xl border p-4"
        >
          {draft ? (
            <DraftView draft={draft} />
          ) : (
            <p className="text-muted-foreground text-sm">
              Not drafted yet. Your agent drafts after you approve the role.
            </p>
          )}
        </section>
      </div>
      {job.history.length > 0 && (
        <ol className="mt-4 grid gap-0.5 text-muted-foreground text-xs">
          {job.history.map((entry) => (
            <li key={`${entry.atMs}-${entry.note}`}>
              {new Date(entry.atMs).toLocaleString()}: {entry.note}
            </li>
          ))}
        </ol>
      )}
    </Page>
  )
}

function DraftView({ draft }: { draft: JobDraft }) {
  return (
    <div className="grid gap-4 text-sm">
      {draft.coverNote && (
        <div>
          <h2 className="mb-1 font-semibold">
            Cover note{' '}
            <span className="font-normal text-muted-foreground text-xs">
              Written for this role
            </span>
          </h2>
          <p className="whitespace-pre-wrap rounded-lg bg-amber-50 p-3 leading-relaxed dark:bg-amber-950/30">
            {draft.coverNote}
          </p>
        </div>
      )}
      {draft.answers.length > 0 && (
        <div>
          <h2 className="mb-1 font-semibold">Answers</h2>
          <dl className="grid gap-2">
            {draft.answers.map((answer) => (
              <div
                key={answer.question}
                className={cn(
                  'rounded-lg p-2',
                  answer.source === 'drafted'
                    ? 'bg-amber-50 dark:bg-amber-950/30'
                    : 'bg-muted/40',
                )}
              >
                <dt className="font-medium">{answer.question}</dt>
                <dd className="whitespace-pre-wrap">{answer.answer}</dd>
                <dd className="mt-0.5 text-muted-foreground text-xs">
                  {SOURCE_LABEL[answer.source]}
                </dd>
              </div>
            ))}
          </dl>
        </div>
      )}
      <div>
        <h2 className="mb-1 font-semibold">
          CV{draft.cvFile ? ` · ${draft.cvFile}` : ''}
        </h2>
        <pre className="max-h-[50vh] overflow-y-auto whitespace-pre-wrap rounded-lg bg-muted/40 p-3 font-sans leading-relaxed">
          {draft.cv || 'Your saved CV, unchanged.'}
        </pre>
      </div>
    </div>
  )
}
