import { DiagnosticsPage } from '@browseros/diagnostics/view'
import type { ReactNode } from 'react'
import { HashRouter, Navigate, Route, Routes } from 'react-router'
import { AppLayout } from '@/components/layout/AppLayout'
import { Page } from '@/components/layout/Page'
import { Analytics } from '@/modules/analytics/Analytics'
import { Audit } from '@/screens/audit/Audit'
import { Cockpit } from '@/screens/cockpit/Cockpit'
import { Accounts } from '@/screens/handsoff/Accounts'
import { Agents } from '@/screens/handsoff/Agents'
import { ErrandPage } from '@/screens/handsoff/ErrandPage'
import { Home } from '@/screens/handsoff/Home'
import { Inbox } from '@/screens/handsoff/Inbox'
import { JobReview } from '@/screens/handsoff/JobReview'
import { Jobs } from '@/screens/handsoff/Jobs'
import { Permissions } from '@/screens/handsoff/Permissions'
import { VaultPage } from '@/screens/handsoff/Vault'
import { Spending } from '@/screens/handsoff/Spending'
import { Mcp } from '@/screens/mcp/Mcp'
import { Pro } from '@/screens/pro/Pro'
import { Settings } from '@/screens/settings/Settings'
import { SkillDetail } from '@/screens/skills/SkillDetail'
import { Skills } from '@/screens/skills/Skills'
import { TaskDetailPage } from '@/screens/task-detail/TaskDetailPage'

/** Mounts the v2 cockpit route tree. */
export function App() {
  return (
    <HashRouter>
      <Analytics />
      <Routes>
        <Route element={<AppLayout />}>
          {/* Juno: Home, Inbox and Activity daily; errands (and a job search's board) open
              from Home; configuration sits under Manage. BrowserOS's cockpit stays reachable. */}
          <Route path="/" element={<Home />} />
          <Route path="/cockpit" element={<Cockpit />} />
          <Route path="/inbox" element={<Inbox />} />
          <Route path="/allow" element={<Navigate to="/inbox" replace />} />
          <Route path="/errands/:errandId" element={<ErrandPage />} />
          <Route path="/agents" element={<Agents />} />
          <Route path="/spending" element={<Spending />} />
          <Route path="/wallet" element={<Navigate to="/spending" replace />} />
          <Route path="/permissions" element={<Permissions />} />
          <Route path="/accounts" element={<Accounts />} />
          <Route path="/jobs" element={<Jobs />} />
          <Route path="/jobs/:jobKey" element={<JobReview />} />
          <Route path="/vault" element={<VaultPage />} />
          <Route path="/profile" element={<Navigate to="/vault" replace />} />
          <Route path="/mcp" element={<Mcp />} />
          <Route
            path="/diagnostics"
            element={
              <Page>
                <DiagnosticsPage />
              </Page>
            }
          />
          <Route path="/skills" element={<Skills />} />
          <Route path="/skills/:name" element={<SkillDetail />} />
          <Route path="/pro" element={<Pro />} />
          <Route path="/ultrafast" element={<Navigate to="/pro" replace />} />
          <Route path="/settings" element={<Settings />} />
          <Route
            path="/audit"
            element={
              <SensitiveRouteContent>
                <Audit />
              </SensitiveRouteContent>
            }
          />
          <Route
            path="/audit/:sessionId"
            element={
              <SensitiveRouteContent>
                <TaskDetailPage />
              </SensitiveRouteContent>
            }
          />
          <Route
            path="/audit/:sessionId/replay"
            element={
              <SensitiveRouteContent>
                <TaskDetailPage focus="player" />
              </SensitiveRouteContent>
            }
          />
        </Route>
        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </HashRouter>
  )
}

/** Blocks task-bearing route bodies from PostHog session snapshots. */
export function SensitiveRouteContent({ children }: { children: ReactNode }) {
  return <div className="ph-no-capture contents">{children}</div>
}
