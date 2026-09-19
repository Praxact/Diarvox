"use client"

import TranscribeAudio from '@/components/workspace/transcribe-audio'

export default function WorkspacePage({ onNavigate }: { onNavigate: (path: string) => void }) {
  return (
    <div className="bg-background overflow-x-hidden">
      <div className="w-full max-w-full min-w-0 overflow-x-hidden p-6 flex flex-col gap-6">
        <div className="flex flex-col gap-1">
          <h1 className="text-xl font-semibold tracking-tight">Workspace</h1>
          <p className="text-sm text-muted-foreground">
            Transcribe audio files with your configured Whisper provider. Results are saved to
            history.
          </p>
        </div>
        <TranscribeAudio onNavigate={onNavigate} />
      </div>
    </div>
  )
}
