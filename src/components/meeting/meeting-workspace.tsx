"use client"

import { useCallback, useEffect, useRef, useState } from "react"
import {
  getSettings,
  listenMeetingLevel,
  listenMeetingStatus,
  meetingCancel,
  meetingStart,
  meetingStatus,
  meetingStop,
  saveSettings,
  type MeetingResult,
  type MeetingSpeakerMode,
  type MeetingStatusEvent,
} from "@/lib/tauri"
import { LevelMeters } from "./level-meters"
import { MeetingControls } from "./meeting-controls"
import { MeetingTranscript } from "./meeting-transcript"
import {
  isMeetingStage,
  type MeetingPhase,
  type MeetingStage,
} from "./meeting-types"

const errorMessage = (error: unknown) =>
  error instanceof Error ? error.message : String(error)

export function MeetingWorkspace() {
  const [phase, setPhase] = useState<MeetingPhase>("idle")
  const [stage, setStage] = useState<MeetingStage | null>(null)
  const [consentAck, setConsentAck] = useState(false)
  const [keepAudio, setKeepAudio] = useState(false)
  const [speakers, setSpeakers] = useState<MeetingSpeakerMode>("diarized")
  const [speakersError, setSpeakersError] = useState<string | null>(null)
  const [levels, setLevels] = useState({ system: 0, mic: 0 })
  const [elapsedSecs, setElapsedSecs] = useState(0)
  const [result, setResult] = useState<MeetingResult | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)

  // Backend elapsed is authoritative at start; the page counts from there.
  const baseElapsedRef = useRef(0)
  const startedAtRef = useRef(0)

  const syncElapsed = useCallback((secs: number) => {
    baseElapsedRef.current = Math.max(0, secs)
    startedAtRef.current = Date.now()
    setElapsedSecs(Math.max(0, secs))
  }, [])

  useEffect(() => {
    if (phase !== "capturing") return
    const tick = () => {
      const elapsed =
        baseElapsedRef.current + (Date.now() - startedAtRef.current) / 1000
      setElapsedSecs(elapsed)
    }
    tick()
    const timer = window.setInterval(tick, 500)
    return () => window.clearInterval(timer)
  }, [phase])

  // Restore an in-flight capture after navigating back to the page.
  useEffect(() => {
    let cancelled = false
    void meetingStatus()
      .then((status) => {
        if (cancelled || !status.active) return
        syncElapsed(status.elapsed_secs)
        setLevels({ system: status.system_level, mic: status.mic_level })
        setKeepAudio(status.keep_audio)
        setPhase("capturing")
      })
      .catch(() => {
        // The page still works; starting reports the real error.
      })
    return () => {
      cancelled = true
    }
  }, [syncElapsed])

  // The meeting page owns this preference, so it loads its own copy instead of
  // relying on the layout's settings snapshot.
  useEffect(() => {
    let cancelled = false
    void getSettings()
      .then((loaded) => {
        if (!cancelled) setSpeakers(loaded.meetingSpeakers)
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [])

  const persistSpeakers = async (mode: MeetingSpeakerMode) => {
    try {
      // Re-read first: the backend may have updated consent after a start, and
      // saving a stale snapshot would overwrite it.
      const current = await getSettings()
      await saveSettings({ ...current, meetingSpeakers: mode })
    } catch (saveError) {
      setSpeakersError(
        `Could not save the label choice: ${errorMessage(saveError)}`,
      )
    }
  }

  const handleSpeakersChange = (mode: MeetingSpeakerMode) => {
    setSpeakers(mode)
    setSpeakersError(null)
    void persistSpeakers(mode)
  }

  const handleStatus = useCallback((event: MeetingStatusEvent) => {
    if (isMeetingStage(event.state)) {
      setStage(event.state)
      return
    }
    switch (event.state) {
      case "capturing":
        setPhase("capturing")
        setStage(null)
        setError(null)
        break
      case "done":
        // The awaiting `meetingStop` call owns the result and the done phase.
        setStage(null)
        break
      case "error":
        setStage(null)
        setPhase("idle")
        setLevels({ system: 0, mic: 0 })
        setKeepAudio(false)
        setError(event.message ?? "Meeting capture stopped unexpectedly.")
        break
      case "cancelled":
        setStage(null)
        setPhase("idle")
        setLevels({ system: 0, mic: 0 })
        setElapsedSecs(0)
        setConsentAck(false)
        setKeepAudio(false)
        break
    }
  }, [])

  // Exactly one status listener and one level listener per mount. Unlisten is
  // deferred until the subscription resolves so navigating away immediately
  // after opening the page cannot leak a listener.
  useEffect(() => {
    let disposed = false
    const cleanups: Array<() => void> = []
    const track = (subscription: Promise<() => void>) => {
      void subscription.then((unlisten) => {
        if (disposed) unlisten()
        else cleanups.push(unlisten)
      })
    }
    track(listenMeetingStatus(handleStatus))
    track(listenMeetingLevel(({ system, mic }) => setLevels({ system, mic })))
    return () => {
      disposed = true
      for (const unlisten of cleanups) unlisten()
      cleanups.length = 0
    }
  }, [handleStatus])

  const handleStart = async () => {
    if (phase !== "idle" && phase !== "done") return
    setError(null)
    setNotice(null)
    setResult(null)
    setStage(null)
    setPhase("starting")
    try {
      const status = await meetingStart(consentAck, speakers, keepAudio)
      syncElapsed(status.elapsed_secs)
      setLevels({ system: status.system_level, mic: status.mic_level })
      setKeepAudio(status.keep_audio)
      setPhase("capturing")
    } catch (startError) {
      setPhase("idle")
      setError(errorMessage(startError))
    }
  }

  const handleStop = async () => {
    if (phase !== "capturing") return
    setError(null)
    setNotice(null)
    setStage(null)
    setPhase("stopping")
    setLevels({ system: 0, mic: 0 })
    try {
      setResult(await meetingStop())
      setPhase("done")
    } catch (stopError) {
      setPhase("idle")
      setError(errorMessage(stopError))
    } finally {
      setStage(null)
      setElapsedSecs(0)
      setConsentAck(false)
      setKeepAudio(false)
    }
  }

  const handleCancel = async () => {
    setError(null)
    setNotice(null)
    try {
      await meetingCancel()
      setNotice("The audio was deleted without transcription.")
    } catch (cancelError) {
      setError(errorMessage(cancelError))
    } finally {
      setPhase("idle")
      setStage(null)
      setLevels({ system: 0, mic: 0 })
      setElapsedSecs(0)
      setResult(null)
      setConsentAck(false)
      setKeepAudio(false)
    }
  }

  return (
    <div className="flex flex-col gap-6">
      <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_22rem]">
        <MeetingControls
          phase={phase}
          elapsedSecs={elapsedSecs}
          consentAck={consentAck}
          keepAudio={keepAudio}
          speakers={speakers}
          speakersError={speakersError}
          error={error}
          notice={notice}
          onConsentChange={setConsentAck}
          onKeepAudioChange={setKeepAudio}
          onSpeakersChange={handleSpeakersChange}
          onStart={() => void handleStart()}
          onStop={() => void handleStop()}
          onCancel={() => void handleCancel()}
          onDismissError={() => setError(null)}
        />
        <LevelMeters system={levels.system} mic={levels.mic} />
      </div>
      <MeetingTranscript phase={phase} stage={stage} result={result} />
    </div>
  )
}
