/**
 * @license
 * Copyright 2026 BrowserOS
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { ChatPanel } from '@/components/chat/ChatPanel'
import { ConnectClaude } from '@/components/chat/ConnectClaude'
import { JunoToolbar } from '@/components/juno/JunoToolbar'
import {
  AnimatedSidebarInset,
  AnimatedSidebarProvider,
} from '@/components/motion/animated-sidebar'
import { ToastHost } from '@/modules/toast/ToastHost'
import { AppSidebar } from './AppSidebar'
import { SIDEBAR_WIDTH } from './layout.constants'
import { PageTransition } from './PageTransition'

/**
 * The only application shell. Every route renders inside it: the persistent
 * sidebar (docked on the left at every width), one scrolling document, and the routed
 * page with its enter transition.
 */
export function AppLayout() {
  return (
    // `open` is pinned so the sidebar always shows its labels, and `docked` keeps it on the
    // left at every window width (Juno: it never folds into a menu button).
    <AnimatedSidebarProvider
      open
      docked
      style={{ '--sidebar-width': `${SIDEBAR_WIDTH}px` }}
    >
      <AppSidebar />
      <AnimatedSidebarInset className="bg-paper">
        <JunoToolbar />
        <PageTransition />
      </AnimatedSidebarInset>
      <ChatPanel />
      <ConnectClaude />
      <ToastHost />
    </AnimatedSidebarProvider>
  )
}
