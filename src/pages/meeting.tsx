"use client"

import { MeetingWorkspace } from "@/components/meeting/meeting-workspace"

export default function MeetingPage() {
  return (
    <div className="bg-background overflow-x-hidden">
      <div className="flex w-full max-w-full min-w-0 flex-col gap-6 overflow-x-hidden p-6">
        <MeetingWorkspace />
      </div>
    </div>
  )
}
