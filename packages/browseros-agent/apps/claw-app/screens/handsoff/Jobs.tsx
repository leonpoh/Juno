/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * The job board, opened from a job-search errand on Home (not from the sidebar). Columns run from "Waiting for your OK" to "Closed"; the two columns
 * that need the person are first and third and carry a count, so the board answers "what do I
 * need to do?" at a glance. Shortlist decisions happen right on the card (Apply / Skip); a card
 * ready for review opens the review screen, where the job sits next to what will be sent.
 */

import { AlertTriangle, ExternalLink } from 'lucide-react'
import { useState } from 'react'
import { useNavigate, useSearchParams } from 'react-router'
import { Page } from '@/components/layout/Page'
import { PageHeader } from '@/components/layout/PageHeader'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'
import {
  useHandsoffLive,
  useJobAction,
  useJobs,
} from '@/modules/handsoff/handsoff.api'
import {
  ago,
  BOARD_COLUMNS,
  columnJobs,
  fitTone,
  JOB_STAGE_LABEL,
  jobsNeedingYou,
} from '@/modules/handsoff/handsoff.helpers'
import type { PipelineJob } from '@/modules/handsoff/handsoff.types'

export function Jobs() {
  useHandsoffLive()
  const pipeline = useJobs()
  const [showSkipped, setShowSkipped] = useState(false)
  // Opened from an errand on Home: that errand's jobs only.
  const [params] = useSearchParams()
  const errand = params.get('errand')
  const jobs = Object.values(pipeline.data?.jobs ?? {}).filter(
    (job) => !errand || job.errand === errand,
  )
  const needing = jobsNeedingYou(jobs)
  const skipped = jobs.filter((job) => job.stage === 'skipped')
  const pacing = pipeline.data?.pacing
  return (
    <Page>
      <PageHeader
        title="Job board"
        back={
          errand
            ? { to: `/errands/${encodeURIComponent(errand)}`, label: 'Errand' }
            : { to: '/', label: 'Home' }
        }
        lede={
          needing > 0
            ? `${needing} ${needing === 1 ? 'decision is' : 'decisions are'} yours. Everything else is moving.`
            : 'Nothing needs you. Agents only apply to roles you approved, and you see every application before it goes.'
        }
      />
      {pacing && (
        <p className="mb-3 text-muted-foreground text-sm">
          Up to {pacing.perDay} applications a day, and {pacing.perEmployer}{' '}
          open with any one employer.
        </p>
      )}
      {jobs.length === 0 ? (
        <p className="rounded-xl border p-6 text-muted-foreground text-sm">
          No jobs yet. Ask your agent to find roles; its shortlist will appear
          here and in the Allow inbox for your OK.
        </p>
      ) : (
        <div className="-mx-2 flex snap-x gap-3 overflow-x-auto px-2 pb-3">
          {BOARD_COLUMNS.map((column) => {
            const list = columnJobs(jobs, column.stages)
            const yours =
              column.stages.includes('proposed') ||
              column.stages.includes('ready_for_review')
            return (
              <section
                key={column.title}
                aria-label={column.title}
                className={cn(
                  'w-64 shrink-0 snap-start self-start rounded-xl border bg-muted/20 p-2',
                  yours &&
                    list.length > 0 &&
                    'border-amber-400 bg-amber-50/60 dark:bg-amber-950/20',
                )}
              >
                <h2 className="mb-2 flex items-center justify-between px-1 font-semibold text-sm">
                  {column.title}
                  <span className="text-muted-foreground tabular-nums">
                    {list.length}
                  </span>
                </h2>
                <div className="grid grid-cols-1 gap-2">
                  {list.map((job) => (
                    <JobCard key={job.key} job={job} />
                  ))}
                </div>
              </section>
            )
          })}
        </div>
      )}
      {skipped.length > 0 && (
        <div className="mt-4">
          <Button
            variant="ghost"
            size="sm"
            onClick={() => setShowSkipped(!showSkipped)}
          >
            {showSkipped ? 'Hide' : 'Show'} {skipped.length} skipped
          </Button>
          {showSkipped && (
            <div className="mt-2 grid gap-2 sm:grid-cols-3">
              {skipped.map((job) => (
                <JobCard key={job.key} job={job} />
              ))}
            </div>
          )}
        </div>
      )}
    </Page>
  )
}

function JobCard({ job }: { job: PipelineJob }) {
  const act = useJobAction()
  const navigate = useNavigate()
  const open = () => navigate(`/jobs/${encodeURIComponent(job.key)}`)
  return (
    <article className="w-full min-w-0 overflow-hidden rounded-lg border bg-background p-3 text-sm shadow-xs">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <p className="truncate font-semibold">{job.company}</p>
          <p className="line-clamp-2">{job.title}</p>
          {job.location && (
            <p className="truncate text-muted-foreground text-xs">
              {job.location}
            </p>
          )}
        </div>
        <span
          className={cn(
            'shrink-0 rounded-full px-2 py-0.5 font-semibold text-xs tabular-nums',
            fitTone(job.fit),
          )}
          title="How well it fits your profile and targets"
        >
          {job.fit}
        </span>
      </div>
      {job.reasons.length > 0 && (
        <p className="mt-1.5 line-clamp-2 text-muted-foreground text-xs">
          {job.reasons.join(' · ')}
        </p>
      )}
      {job.flags.length > 0 && (
        <p className="mt-1.5 flex gap-1 text-rose-700 text-xs dark:text-rose-300">
          <AlertTriangle className="size-3.5 shrink-0" aria-hidden />
          Check first: {job.flags.join(', ')}
        </p>
      )}
      {job.aggregator && (
        <p className="mt-1 text-muted-foreground text-xs">
          From a job board; your agent will look for the employer's own page.
        </p>
      )}
      <p className="mt-1.5 text-muted-foreground text-xs">
        {JOB_STAGE_LABEL[job.stage]} · {ago(job.updatedMs)}
      </p>
      <div className="mt-2 flex flex-wrap gap-1.5">
        {job.stage === 'proposed' && (
          <>
            <Button
              size="sm"
              onClick={() =>
                act.mutate({ jobKey: job.key, action: 'shortlist' })
              }
            >
              Apply
            </Button>
            <Button
              size="sm"
              variant="outline"
              onClick={() => act.mutate({ jobKey: job.key, action: 'skip' })}
            >
              Skip
            </Button>
          </>
        )}
        {job.stage === 'skipped' && (
          <Button
            size="sm"
            variant="outline"
            onClick={() => act.mutate({ jobKey: job.key, action: 'shortlist' })}
          >
            Apply after all
          </Button>
        )}
        {job.stage === 'ready_for_review' && (
          <Button size="sm" onClick={open}>
            Review
          </Button>
        )}
        {job.stage !== 'ready_for_review' && job.stage !== 'proposed' && (
          <Button size="sm" variant="ghost" onClick={open}>
            Open
          </Button>
        )}
        <Button
          size="icon-sm"
          variant="ghost"
          aria-label="Open posting"
          onClick={() => window.open(job.url, '_blank', 'noopener')}
        >
          <ExternalLink />
        </Button>
      </div>
    </article>
  )
}
