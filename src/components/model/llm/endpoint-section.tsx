'use client'

import { Server } from 'lucide-react'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'

export function EndpointSection({
  baseUrl,
  onBaseUrlChange,
}: {
  baseUrl: string
  onBaseUrlChange?: (baseUrl: string) => void
}) {
  return (
    <div className="grid gap-2">
      <Label htmlFor="llmBaseUrl" className="flex items-center gap-2">
        <Server className="size-4 text-muted-foreground" />
        Local endpoint
      </Label>
      <Input
        id="llmBaseUrl"
        type="url"
        value={baseUrl}
        onChange={(event) => onBaseUrlChange?.(event.target.value)}
        placeholder="http://localhost:11434/v1"
        autoComplete="off"
        spellCheck={false}
        aria-describedby="llmBaseUrl-hint"
        className="font-mono text-sm"
      />
      <p id="llmBaseUrl-hint" className="text-xs text-muted-foreground">
        OpenAI-compatible base URL ending in <code>/v1</code>. Loopback hosts may use{' '}
        <code>http</code>; remote hosts require <code>https</code>.
      </p>
    </div>
  )
}
