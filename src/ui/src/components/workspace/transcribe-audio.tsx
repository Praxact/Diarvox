"use client"

import { useEffect, useState } from 'react'
import { ArrowRight, FolderOpen, Link2, Mic } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { RecordAudio } from './record-audio'
import { UploadAudio } from './upload-audio'
import { UrlAudio } from './url-audio'
import { listHistory } from '@/lib/tauri'
import { cn } from '@/lib/utils'

export function TranscribeAudio({
  onNavigate,
  className,
}: {
  onNavigate: (path: string) => void
  className?: string
}) {
  const [savedCount, setSavedCount] = useState<number | null>(null)

  useEffect(() => {
    let cancelled = false
    listHistory()
      .then((entries) => {
        if (!cancelled) setSavedCount(entries.length)
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [])

  return (
    <div className={cn('flex flex-col gap-4', className)}>
      <Tabs defaultValue="file">
        <TabsList className="grid h-14! w-full grid-cols-3 divide-x divide-border rounded-xl border bg-card p-1.5">
          <TabsTrigger value="file" className="h-11 gap-2">
            <FolderOpen />
            From file
          </TabsTrigger>
          <TabsTrigger value="record" className="h-11 gap-2">
            <Mic />
            Record
          </TabsTrigger>
          <TabsTrigger value="url" className="h-11 gap-2">
            <Link2 />
            From URL
          </TabsTrigger>
        </TabsList>
        <div
          className="flex flex-wrap items-center justify-center gap-x-1 gap-y-0 text-center text-sm text-muted-foreground"
          aria-live="polite"
        >
          <span>
            {savedCount === null
              ? 'Loading saved transcripts…'
              : `You have ${savedCount} saved transcript${savedCount === 1 ? '' : 's'}.`}
          </span>
          <Button
            variant="link"
            size="sm"
            className="gap-1 px-1"
            onClick={() => onNavigate('/dashboard')}
          >
            View Dashboard
            <ArrowRight />
          </Button>
        </div>
        <TabsContent value="file">
          <UploadAudio />
        </TabsContent>
        <TabsContent value="record">
          <RecordAudio />
        </TabsContent>
        <TabsContent value="url">
          <UrlAudio />
        </TabsContent>
      </Tabs>
    </div>
  )
}

export default TranscribeAudio
