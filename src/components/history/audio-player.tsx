'use client'

import { useEffect, useRef, useState, type ChangeEvent, type SyntheticEvent } from 'react'
import { Loader2, Pause, Play, TriangleAlert } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { recordingAssetUrl } from '@/lib/tauri'

type PlayerStatus = 'loading' | 'ready' | 'unavailable'

function formatPlaybackTime(seconds: number): string {
  const total = Math.max(0, Math.floor(Number.isFinite(seconds) ? seconds : 0))
  const hours = Math.floor(total / 3600)
  const minutes = Math.floor((total % 3600) / 60)
  const secs = String(total % 60).padStart(2, '0')
  return hours > 0 ? `${hours}:${String(minutes).padStart(2, '0')}:${secs}` : `${minutes}:${secs}`
}

export function AudioPlayer({ recordingId }: { recordingId: string }) {
  const audioRef = useRef<HTMLAudioElement>(null)
  const [src, setSrc] = useState<string | null>(null)
  const [status, setStatus] = useState<PlayerStatus>('loading')
  const [playing, setPlaying] = useState(false)
  const [duration, setDuration] = useState(0)
  const [currentTime, setCurrentTime] = useState(0)

  useEffect(() => {
    let cancelled = false
    void recordingAssetUrl(recordingId)
      .then((url) => {
        if (!cancelled) setSrc(url)
      })
      .catch(() => {
        if (!cancelled) setStatus('unavailable')
      })
    return () => {
      cancelled = true
    }
  }, [recordingId])

  useEffect(() => {
    const audio = audioRef.current
    return () => {
      audio?.pause()
    }
  }, [src])

  const handleLoadedMetadata = (event: SyntheticEvent<HTMLAudioElement>) => {
    const audio = event.currentTarget
    setDuration(Number.isFinite(audio.duration) ? audio.duration : 0)
    setCurrentTime(audio.currentTime)
    setStatus('ready')
  }

  const handleTimeUpdate = (event: SyntheticEvent<HTMLAudioElement>) => {
    setCurrentTime(event.currentTarget.currentTime)
  }

  const handleSeek = (event: ChangeEvent<HTMLInputElement>) => {
    const audio = audioRef.current
    const next = event.currentTarget.valueAsNumber
    if (!audio || !Number.isFinite(next)) return
    audio.currentTime = next
    setCurrentTime(next)
  }

  const togglePlayback = () => {
    const audio = audioRef.current
    if (!audio) return
    if (!audio.paused) {
      audio.pause()
      return
    }
    void audio.play().catch(() => {
      setPlaying(false)
      setStatus('unavailable')
    })
  }

  if (status === 'unavailable') {
    return (
      <div
        role="status"
        className="flex min-h-7 items-center gap-1.5 text-xs text-muted-foreground"
      >
        <TriangleAlert className="size-3.5 text-destructive" aria-hidden="true" />
        Recording unavailable
      </div>
    )
  }

  return (
    <div className="flex min-h-7 min-w-0 flex-1 items-center gap-2 sm:max-w-sm">
      {src && (
        <audio
          ref={audioRef}
          src={src}
          preload="metadata"
          className="hidden"
          onLoadedMetadata={handleLoadedMetadata}
          onTimeUpdate={handleTimeUpdate}
          onPlay={() => setPlaying(true)}
          onPause={() => setPlaying(false)}
          onEnded={(event) => {
            event.currentTarget.currentTime = 0
            setCurrentTime(0)
            setPlaying(false)
          }}
          onError={() => {
            setPlaying(false)
            setStatus('unavailable')
          }}
        />
      )}
      {status === 'loading' ? (
        <div
          role="status"
          className="flex items-center gap-1.5 text-xs text-muted-foreground"
        >
          <Loader2
            className="size-3.5 animate-spin motion-reduce:animate-none"
            aria-hidden="true"
          />
          Loading recording…
        </div>
      ) : (
        <>
          <Button
            type="button"
            variant="outline"
            size="icon-sm"
            aria-label={playing ? 'Pause recording' : 'Play recording'}
            onClick={togglePlayback}
          >
            {playing ? (
              <Pause className="size-3.5" aria-hidden="true" />
            ) : (
              <Play className="size-3.5 fill-current" aria-hidden="true" />
            )}
          </Button>
          <input
            type="range"
            min={0}
            max={duration || 0}
            step={0.1}
            value={Math.min(currentTime, duration || 0)}
            disabled={duration <= 0}
            aria-label="Seek recording"
            aria-valuetext={`${formatPlaybackTime(currentTime)} of ${formatPlaybackTime(duration)}`}
            onChange={handleSeek}
            className="h-1.5 min-w-0 flex-1 cursor-pointer accent-primary disabled:cursor-not-allowed disabled:opacity-50"
          />
          <span className="shrink-0 text-xs tabular-nums text-muted-foreground">
            {formatPlaybackTime(currentTime)} / {formatPlaybackTime(duration)}
          </span>
        </>
      )}
    </div>
  )
}
