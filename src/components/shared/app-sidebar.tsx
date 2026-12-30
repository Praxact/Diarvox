"use client"

import * as React from "react"
import { AudioLines, AudioWaveform, Cpu, FileAudio, History, LayoutDashboard, Moon, Settings2, Sun, UsersRound, type LucideIcon } from "lucide-react"

import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarRail,
} from "@/components/ui/sidebar"
import { useTheme } from "@/components/shared/theme-provider"

const mainItems: NavItem[] = [
  {
    title: "Dashboard",
    url: "/dashboard",
    icon: LayoutDashboard,
  },
  {
    title: "Workspace",
    url: "/workspace",
    icon: FileAudio,
  },
  {
    title: "Meeting",
    url: "/meeting",
    icon: UsersRound,
  },
  {
    title: "History",
    url: "/history",
    icon: History,
  },
]

const settingsItems: NavItem[] = [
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
]

type NavItem = {
  title: string
  url: string
  icon: LucideIcon
}

function NavMenuItems({
  items,
  activeRoute,
  onNavigate,
  hasUpdate = false,
}: {
  items: NavItem[]
  activeRoute: string
  onNavigate: (path: string) => void
  hasUpdate?: boolean
}) {
  return (
    <>
      {items.map((item) => {
        const showUpdateIndicator = hasUpdate && item.url === "/general"
        return (
          <SidebarMenuItem key={item.title}>
            <SidebarMenuButton
              tooltip={item.title}
              isActive={activeRoute === item.url}
              onClick={() => onNavigate(item.url)}
            >
              {showUpdateIndicator ? (
                <span className="relative">
                  <item.icon />
                  <span
                    className="absolute -top-0.5 -right-0.5 size-1.5 rounded-full bg-primary"
                    aria-hidden="true"
                  />
                </span>
              ) : (
                <item.icon />
              )}
              <span>{item.title}</span>
              {showUpdateIndicator && (
                <span className="sr-only"> (update available)</span>
              )}
            </SidebarMenuButton>
          </SidebarMenuItem>
        )
      })}
    </>
  )
}

export function AppSidebar({
  activeRoute,
  onNavigate,
  hasUpdate = false,
  ...props
}: React.ComponentProps<typeof Sidebar> & {
  activeRoute: string
  onNavigate: (path: string) => void
  hasUpdate?: boolean
}) {
  const { theme, setTheme } = useTheme()
  const isDark =
    theme === "dark" ||
    (theme === "system" &&
      typeof window !== "undefined" &&
      window.matchMedia("(prefers-color-scheme: dark)").matches)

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
                <span className="truncate font-medium">Diarvox</span>
              </div>
            </SidebarMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarHeader>

      <SidebarContent>
        <SidebarMenu className="gap-1 p-2">
          <NavMenuItems items={mainItems} activeRoute={activeRoute} onNavigate={onNavigate} />
        </SidebarMenu>

        <SidebarGroup>
          <SidebarGroupLabel className="font-mono text-[10px] tracking-[0.14em] uppercase">
            Settings
          </SidebarGroupLabel>
          <SidebarGroupContent>
            <SidebarMenu className="gap-1">
              <NavMenuItems
                items={settingsItems}
                activeRoute={activeRoute}
                onNavigate={onNavigate}
                hasUpdate={hasUpdate}
              />
            </SidebarMenu>
          </SidebarGroupContent>
        </SidebarGroup>
      </SidebarContent>

      <SidebarFooter>
        <SidebarMenu>
          <SidebarMenuItem>
            <SidebarMenuButton
              tooltip="Toggle theme"
              onClick={() => setTheme(isDark ? "light" : "dark")}
            >
              {isDark ? <Sun /> : <Moon />}
              <span>Theme</span>
            </SidebarMenuButton>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarFooter>

      <SidebarRail />
    </Sidebar>
  )
}
