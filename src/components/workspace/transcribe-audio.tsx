"use client"

import { FolderOpen, Link2, Mic } from 'lucide-react'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { RecordAudio } from './record-audio'
import { UploadAudio } from './upload-audio'
import { UrlAudio } from './url-audio'
import { cn } from '@/lib/utils'

export function TranscribeAudio({ className }: { className?: string }) {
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
