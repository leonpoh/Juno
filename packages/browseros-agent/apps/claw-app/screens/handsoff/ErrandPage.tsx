/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * One errand, everything about it on one page: its card (status, progress, pause, redirect),
 * what it needs from the person (its Inbox items, decided right here), each agent's plain-words
 * timeline with replay, and for a job search its job board. Errands are the person's tasks;
 * this is where a task lives, so tasks never need their own sidebar entries.
 */

import { BriefcaseBusiness, History } from 'lucide-react'
import { Link, useParams } from 'react-router'
import { Page } from '@/components/layout/Page'
import { PageHeader } from '@/components/layout/PageHeader'
import { buttonVariants } from '@/components/ui/button'
import {
  useAllowInbox,
  useHandsoffLive,
  useJobs,
  useMission,
} from '@/modules/handsoff/handsoff.api'
import { byLane } from '@/modules/handsoff/handsoff.helpers'
import { AgentDetail, ErrandCardView } from './Home'
import { ItemCard } from './Inbox'
import { StepList } from './StepList'

export function ErrandPage() {
  useHandsoffLive()
  const { errandId = '' } = useParams()
  const mission = useMission()
  const inbox = useAllowInbox()
  const jobs = useJobs()
  const errand = mission.data?.errands.find((e) => e.id === errandId)
  const items = (inbox.data?.groups ?? [])
    .flatMap((g) => g.items)
    .filter((item) => item.errand === errandId)
  const lanes = byLane(items)
  const asks = [...lanes.approve, ...lanes.do, ...lanes.answer]
  const jobCount = Object.values(jobs.data?.jobs ?? {}).filter(
    (job) => job.errand === errandId,
  ).length

  if (mission.isSuccess && !errand) {
    return (
      <Page>
        <PageHeader
          title="Errand not found"
          back={{ to: '/', label: 'Home' }}
          lede="It may have been cleared. Everything it did is still in Activity."
        />
      </Page>
    )
  }
  return (
    <Page>
      <PageHeader
        title={errand?.goal ?? 'Errand'}
        back={{ to: '/', label: 'Home' }}
        actions={
          <div className="flex gap-2">
            {jobCount > 0 && (
              <Link
                to={`/jobs?errand=${encodeURIComponent(errandId)}`}
                className={buttonVariants({ variant: 'outline' })}
              >
                <BriefcaseBusiness /> Job board ({jobCount})
              </Link>
            )}
            <Link to="/audit" className={buttonVariants({ variant: 'ghost' })}>
              <History /> Activity
            </Link>
          </div>
        }
      />
      {errand && <ErrandCardView errand={errand} />}
      {asks.length > 0 && (
        <section aria-label="Needs you" className="mt-6">
          <h2 className="mb-2 font-semibold">Needs you</h2>
          <div className="grid gap-2">
            {asks.map((item) => (
              <ItemCard key={item.id} item={item} />
            ))}
          </div>
        </section>
      )}
      {lanes.updates.length > 0 && (
        <section aria-label="Updates" className="mt-6">
          <h2 className="mb-2 font-semibold text-muted-foreground">Updates</h2>
          <div className="grid gap-2">
            {lanes.updates.map((item) => (
              <ItemCard key={item.id} item={item} compact />
            ))}
          </div>
        </section>
      )}
      {errand && errand.agents.length > 0 && (
        <section aria-label="Agents" className="mt-6 grid gap-5">
          <h2 className="font-semibold">What each agent is doing</h2>
          {errand.agents.map((agent) => (
            <AgentDetail key={agent.session} agent={agent} />
          ))}
        </section>
      )}
      <div className="mt-6">
        <StepList errand={errandId} />
      </div>
    </Page>
  )
}
