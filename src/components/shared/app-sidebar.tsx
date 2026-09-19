"use client"

import * as React from "react"
import { AudioLines, AudioWaveform, Cpu, FileAudio, LayoutDashboard, Settings2 } from "lucide-react"

import {
  Sidebar,
  SidebarContent,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarRail,
} from "@/components/ui/sidebar"

const navItems = [
  {
    title: "Dashboard",
    url: "/dashboard",
    icon: LayoutDashboard,
  },
  {
    title: "General",
    url: "/general",
    icon: Settings2,
  },
  {
    title: "Models",
    url: "/models",
    icon: Cpu,
  },
  {
    title: "Visualizer",
    url: "/visualizer",
    icon: AudioLines,
  },
  {
    title: "Workspace",
    url: "/workspace",
    icon: FileAudio,
  },
]

export function AppSidebar({
  activeRoute,
  onNavigate,
  ...props
}: React.ComponentProps<typeof Sidebar> & {
  activeRoute: string
  onNavigate: (path: string) => void
}) {
  return (
    <Sidebar collapsible="icon" {...props}>
      <SidebarHeader>
        <SidebarMenu>
          <SidebarMenuItem>
            <SidebarMenuButton size="lg" className="pointer-events-none">
              <div className="flex aspect-square size-8 items-center justify-center rounded-lg bg-sidebar-primary text-sidebar-primary-foreground">
                <AudioWaveform className="size-4" />
              </div>
              <div className="grid flex-1 text-left text-sm leading-tight">
                <span className="truncate font-medium">Dictation</span>
                <span className="truncate text-xs text-muted-foreground">Local daemon</span>
              </div>
            </SidebarMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarHeader>

      <SidebarContent>
        <SidebarMenu className="gap-1 p-2">
          {navItems.map((item) => (
            <SidebarMenuItem key={item.title}>
              <SidebarMenuButton
                tooltip={item.title}
                isActive={activeRoute === item.url}
                onClick={() => onNavigate(item.url)}
              >
                <item.icon />
                <span>{item.title}</span>
              </SidebarMenuButton>
            </SidebarMenuItem>
          ))}
        </SidebarMenu>
      </SidebarContent>

      <SidebarRail />
    </Sidebar>
  )
}
