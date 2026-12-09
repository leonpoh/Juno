/**
 * @license
 * Copyright 2026 Juno contributors
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * Which browser profile an agent works in, on its Agents card. "Your own profile" is the
 * person's signed-in Default profile (plain BrowserOS behaviour). Any other profile keeps the
 * agent's cookies and logins apart: Juno refuses its calls anywhere else, reads included, so a
 * research agent can't reach the person's bank tab. Profiles are made in the browser's own
 * profile menu; this only chooses among them.
 */

import { UserRoundCog } from 'lucide-react'
import {
  useAssignProfile,
  useBrowserProfiles,
} from '@/modules/handsoff/handsoff.api'

const OWN = ''

export function BrowserProfilePicker({
  agent,
  parent,
}: {
  agent: string
  parent?: string
}) {
  const profiles = useBrowserProfiles()
  const assign = useAssignProfile()
  const data = profiles.data
  if (parent) {
    const inherited = data?.agents[parent]
    return (
      <p className="mt-2 flex items-center gap-1.5 text-muted-foreground text-sm">
        <UserRoundCog className="size-4" />
        Works in{' '}
        {inherited ? `the "${inherited.name}" profile` : 'your own profile'},
        like {parent}
      </p>
    )
  }
  const current = data?.agents[agent]
  // Only profiles other than the person's own Default can be given to an agent.
  const choices = (data?.profiles ?? []).filter(
    (profile) => profile.directory !== 'Default',
  )
  return (
    <div className="mt-2 flex flex-wrap items-center gap-2 text-sm">
      <UserRoundCog className="size-4 text-muted-foreground" />
      <label htmlFor={`profile-${agent}`} className="text-muted-foreground">
        Works in
      </label>
      <select
        id={`profile-${agent}`}
        className="rounded-md border bg-background px-2 py-1"
        value={current?.id ?? OWN}
        disabled={assign.isPending || !data}
        onChange={(event) => {
          const chosen = choices.find((p) => p.id === event.target.value)
          assign.mutate({
            agent,
            profile: chosen ? { id: chosen.id, name: chosen.name } : null,
          })
        }}
      >
        <option value={OWN}>Your own profile (signed in as you)</option>
        {choices.map((profile) => (
          <option key={profile.id} value={profile.id}>
            {profile.name}: its own cookies and logins
          </option>
        ))}
        {current && !choices.some((p) => p.id === current.id) && (
          <option value={current.id}>{current.name} (not found)</option>
        )}
      </select>
      {current ? (
        <span className="text-muted-foreground">
          Juno keeps it out of your own tabs and logins.
        </span>
      ) : choices.length === 0 ? (
        <span className="text-muted-foreground">
          Make another profile in the browser's profile menu to keep an agent
          apart.
        </span>
      ) : null}
      {data?.error && (
        <span className="text-amber-700 dark:text-amber-300">{data.error}</span>
      )}
    </div>
  )
}
