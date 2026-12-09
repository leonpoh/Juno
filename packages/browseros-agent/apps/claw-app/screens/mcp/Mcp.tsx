import { TriangleAlert } from 'lucide-react'
import type { ReactNode } from 'react'
import type { Harness } from '@/components/harness/harness.types'
import { Page } from '@/components/layout/Page'
import { PageHeader } from '@/components/layout/PageHeader'
import { Card } from '@/components/motion/card'
import { Skeleton } from '@/components/ui/skeleton'
import type { ConnectionState } from '@/modules/api/connections.hooks'
import { ClaudeDesktopCard } from './ClaudeDesktopCard'
import { ConnectionRow } from './ConnectionRow'
import { ManualSetupCard } from './ManualSetupCard'
import { McpAddressCard } from './McpAddressCard'
import { type ConnectedAgentsData, useConnectedAgentsData } from './mcp.data'

/**
 * Which outside AI agents can use Juno, each with one button to connect or disconnect. Juno's own
 * chat needs none of this. The raw address and the by-hand setup wait under "Using another agent?".
 */
export function Mcp() {
  const data = useConnectedAgentsData()
  const rows = [...data.connected, ...data.notConnected].sort(
    (a, b) => Number(b.installed) - Number(a.installed),
  )

  return (
    <Page>
      <PageHeader
        title="Connections"
        lede="Juno’s own chat already works, on your Claude account, with no setup. Connect another AI agent here only if you want it to use this browser too."
      />

      {data.isError ? (
        <Card
          size="compact"
          className="flex-row items-center gap-4 border-border-2 bg-card px-[22px] py-5 shadow-card"
        >
          <span
            aria-hidden
            className="grid size-11 shrink-0 place-items-center rounded-full bg-red-tint text-red-ink"
          >
            <TriangleAlert className="size-5" />
          </span>
          <span className="flex min-w-0 flex-col gap-0.5">
            <span className="font-bold text-[16px] text-cyanotype-ink">
              Couldn’t check your agents
            </span>
            <span className="text-[14.5px] text-ink-2">
              Check that Juno is running, then open this page again.
            </span>
          </span>
        </Card>
      ) : (
        <Group
          title="AI agents"
          count={
            data.isLoading
              ? undefined
              : `${data.connectedCount} of ${data.total} connected`
          }
        >
          <ClaudeDesktopCard />
          {data.isLoading ? (
            <RowsSkeleton />
          ) : (
            <AgentRows rows={rows} data={data} />
          )}
        </Group>
      )}

      <details className="group rounded-xl border border-border-2 bg-card px-[18px] py-3 shadow-card">
        <summary className="cursor-pointer font-semibold text-[15px] text-cyanotype-ink">
          Using another agent?
        </summary>
        <div className="mt-3 flex flex-col gap-3">
          <p className="text-[14px] text-ink-2">
            An agent that isn’t listed can still use Juno: give it this address
            as an MCP server. It only works on this computer.
          </p>
          <McpAddressCard endpointUrl={data.endpointUrl} />
          <ManualSetupCard endpointUrl={data.endpointUrl} />
        </div>
      </details>
    </Page>
  )
}

// ---------------------------------------------------------------------------

function Group({
  title,
  count,
  children,
}: {
  title: string
  count?: string
  children: ReactNode
}) {
  return (
    <section aria-label={title} className="flex flex-col gap-3.5">
      <div className="flex items-baseline justify-between gap-4">
        <h2 className="font-bold text-[19px] text-cyanotype-ink tracking-[-0.015em]">
          {title}
        </h2>
        {count ? (
          <span className="text-[13.5px] text-ink-3 tabular-nums">{count}</span>
        ) : null}
      </div>
      <RowsCard>{children}</RowsCard>
    </section>
  )
}

function RowsCard({ children }: { children: ReactNode }) {
  return (
    <Card
      size="compact"
      className="gap-0 overflow-hidden border-border-2 bg-card py-0 shadow-card"
    >
      <ul className="flex flex-col divide-y divide-border-2">{children}</ul>
    </Card>
  )
}

function AgentRows({
  rows,
  data,
}: {
  rows: ConnectionState[]
  data: ConnectedAgentsData
}) {
  return rows.map((state) => {
    const harness = state.harness as Harness
    return (
      <ConnectionRow
        key={harness}
        state={state}
        isPending={data.pendingHarness === harness}
        errorMessage={data.errorFor(harness)}
        onConnect={() => data.connect(harness)}
        onDisconnect={() => data.disconnect(harness)}
      />
    )
  })
}

function RowsSkeleton() {
  return ['s1', 's2', 's3'].map((id) => (
    <li key={id} className="flex items-center gap-4 px-[18px] py-4">
      <Skeleton className="size-11 rounded-md" />
      <div className="flex flex-1 flex-col gap-2">
        <Skeleton className="h-4 w-32" />
        <Skeleton className="h-3.5 w-24" />
      </div>
      <Skeleton className="h-8 w-24 rounded-md" />
    </li>
  ))
}
