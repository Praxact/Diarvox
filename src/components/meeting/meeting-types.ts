/** UI state machine for the meeting page. */
export type MeetingPhase = 'idle' | 'starting' | 'capturing' | 'stopping' | 'done'

/** Batch stages the backend reports while `meeting_stop` runs. */
export type MeetingStage = 'transcribing' | 'labeling' | 'merging'

export function isMeetingStage(value: string): value is MeetingStage {
  return value === 'transcribing' || value === 'labeling' || value === 'merging'
}

/** `mm:ss`, or `h:mm:ss` once a meeting passes an hour. */
export function formatMeetingClock(totalSecs: number): string {
  const secs = Math.max(0, Math.floor(totalSecs))
  const hours = Math.floor(secs / 3600)
  const minutes = Math.floor((secs % 3600) / 60)
  const seconds = String(secs % 60).padStart(2, '0')
  if (hours > 0) return `${hours}:${String(minutes).padStart(2, '0')}:${seconds}`
  return `${String(minutes).padStart(2, '0')}:${seconds}`
}
