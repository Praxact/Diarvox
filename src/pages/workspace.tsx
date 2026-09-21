"use client"

import TranscribeAudio from '@/components/workspace/transcribe-audio'

export default function WorkspacePage() {
  return (
    <div className="bg-background overflow-x-hidden">
      <div className="w-full max-w-full min-w-0 overflow-x-hidden p-6 flex flex-col gap-6">
        <TranscribeAudio />
      </div>
    </div>
  )
}
