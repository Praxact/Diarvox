"use client"

// Workspace batch queues, held OUTSIDE React's mount lifecycle so runs
// survive tab and page switches: the async transcribe loops close over this
// module state, not component state, so unmounting a tab neither stops an
// in-flight job nor drops finished items. Session-only by design (CON-003):
// everything resets on app reload. The Record tab is intentionally excluded
// (live mic capture cannot outlive its component).
//
// Progress routing: one app-lifetime Tauri subscription dispatches
// `workspace:transcribe-progress` events by their `source` field, so the two
// tabs never cross-talk even when both run.

import { useEffect, useMemo, useState, useSyncExternalStore } from 'react'
import {
  diarizationModelStatus,
  isTauri,
  listenTranscribeProgress,
  pickAudioFiles,
  relabelTranscription,
  transcribeAudioFile,
  transcribeAudioUrl,
  type FileTranscriptionResult,
  type TranscribeProgress,
} from '@/lib/tauri'

// ── Shared store plumbing ─────────────────────────────────────────────

type Listener = () => void

function createEmitter() {
  const listeners = new Set<Listener>()
  return {
    subscribe: (listener: Listener) => {
      listeners.add(listener)
      return () => {
        listeners.delete(listener)
      }
    },
    emit: () => {
      listeners.forEach((listener) => listener())
    },
  }
}

// ── File queue ────────────────────────────────────────────────────────

export const AUDIO_EXTENSIONS = ['wav', 'mp3', 'm4a', 'ogg', 'mp4', 'aac', 'flac'] as const
export const MAX_FILE_LABEL = 'Up to 500 MB per file'

export type QueueStatus = 'queued' | 'transcribing' | 'done' | 'error'

export type QueueItem = {
  id: string
  path: string
  name: string
  status: QueueStatus
  chunk: number
  chunks: number
  labeling: boolean
  wantLabels: boolean
  result?: FileTranscriptionResult
  message?: string
}

type FileSnapshot = {
  items: QueueItem[]
  isPicking: boolean
  isTranscribing: boolean
  activeId: string | null
  notice: string | null
}

const fileNewId = () =>
  globalThis.crypto?.randomUUID?.() ?? `file-${Date.now()}-${Math.floor(Math.random() * 1e6)}`

const basename = (path: string) => path.split(/[\\/]/).pop() ?? path

const isSupported = (path: string) => {
  const ext = path.split('.').pop()?.toLowerCase() ?? ''
  return (AUDIO_EXTENSIONS as readonly string[]).includes(ext)
}

const exceptKnown = (paths: string[], known: ReadonlySet<string>): string[] => {
  const seen = new Set(known)
  return paths.filter((path) => {
    if (seen.has(path)) return false
    seen.add(path)
    return true
  })
}

const appendFreshItems = (prev: QueueItem[], valid: string[]): QueueItem[] => {
  const fresh = exceptKnown(
    valid,
    new Set(prev.map((item) => item.path)),
  ).map((path) => ({
    id: fileNewId(),
    path,
    name: basename(path),
    status: 'queued' as const,
    chunk: 0,
    chunks: 0,
    labeling: false,
    wantLabels: false,
  }))
  return fresh.length > 0 ? [...prev, ...fresh] : prev
}

const unsupportedNotice = (rejected: number): string | null =>
  rejected > 0
    ? `Skipped ${rejected} unsupported ${rejected === 1 ? 'file' : 'files'}. Use: ${AUDIO_EXTENSIONS.join(', ')}`
    : null

let fileState: FileSnapshot = {
  items: [],
  isPicking: false,
  isTranscribing: false,
  activeId: null,
  notice: null,
}
const fileEmitter = createEmitter()

function setFile(next: Partial<FileSnapshot> | ((s: FileSnapshot) => FileSnapshot)) {
  fileState = typeof next === 'function' ? next(fileState) : { ...fileState, ...next }
  fileEmitter.emit()
}

function mapFileItems(map: (items: QueueItem[]) => QueueItem[]) {
  setFile((s) => ({ ...s, items: map(s.items) }))
}

function stageFilePaths(paths: string[]) {
  const valid = paths.filter(isSupported)
  const rejected = paths.length - valid.length
  if (valid.length > 0) {
    setFile((s) => ({ ...s, items: appendFreshItems(s.items, valid) }))
  }
  setFile({ notice: unsupportedNotice(rejected) })
}

async function browseFiles() {
  setFile({ isPicking: true })
  try {
    stageFilePaths(await pickAudioFiles())
  } finally {
    setFile({ isPicking: false })
  }
}

function removeFileItem(id: string) {
  mapFileItems((items) => items.filter((item) => item.id !== id))
}

function setFileItemLabels(id: string, value: boolean) {
  mapFileItems((items) =>
    items.map((item) => (item.id === id ? { ...item, wantLabels: value } : item)),
  )
}

async function transcribeFileQueue() {
  if (fileState.isTranscribing) return
  setFile({ isTranscribing: true, notice: null })
  // Drain loop (not a one-shot snapshot): files staged mid-run are picked
  // up in the next pass, so the user never presses Transcribe twice.
  for (;;) {
    const targets = fileState.items.filter((item) => item.status === 'queued')
    if (targets.length === 0) break
    for (const target of targets) {
      setFile({ activeId: target.id })
      mapFileItems((items) =>
        items.map((item) =>
          item.id === target.id
            ? { ...item, status: 'transcribing', chunk: 0, chunks: 0, labeling: false }
            : item,
        ),
      )
      try {
        // react-doctor-disable-next-line react-doctor/async-await-in-loop -- sequential by design: whisper-cli is single-flight; parallel runs contend CPU/VRAM and break progress routing
        const result = await transcribeAudioFile(target.path, target.wantLabels)
        mapFileItems((items) =>
          items.map((item) =>
            item.id === target.id
              ? { ...item, status: 'done', result, labeling: false }
              : item,
          ),
        )
      } catch (error: unknown) {
        const message = error instanceof Error ? error.message : String(error)
        mapFileItems((items) =>
          items.map((item) =>
            item.id === target.id
              ? { ...item, status: 'error', message, labeling: false }
              : item,
          ),
        )
      }
    }
  }
  setFile({ activeId: null, isTranscribing: false })
}

async function retryFileItem(id: string) {
  if (fileState.isPicking || fileState.isTranscribing) return
  const target = fileState.items.find((item) => item.id === id)
  if (!target || target.status !== 'error') return
  setFile({ isTranscribing: true, notice: null, activeId: target.id })
  mapFileItems((items) =>
    items.map((item) =>
      item.id === target.id
        ? { ...item, status: 'transcribing', chunk: 0, chunks: 0, labeling: false, message: undefined }
        : item,
    ),
  )
  try {
      const result = await transcribeAudioFile(target.path, target.wantLabels)
      mapFileItems((items) =>
        items.map((item) =>
          item.id === target.id
            ? { ...item, status: 'done', result, message: undefined, labeling: false }
            : item,
        ),
      )
    } catch (error: unknown) {
      const message = error instanceof Error ? error.message : String(error)
      mapFileItems((items) =>
        items.map((item) =>
          item.id === target.id
            ? { ...item, status: 'error', message, labeling: false }
            : item,
        ),
      )
    } finally {
      setFile({ activeId: null, isTranscribing: false })
    }
  }

// Labels-only retry for done items whose transcript survived but whose
// labeling pass failed. Reuses the cached segments — no re-transcription.
async function retryFileLabels(id: string) {
  if (fileState.isPicking || fileState.isTranscribing) return
  const target = fileState.items.find((item) => item.id === id)
  const segments = target?.result?.segments
  if (!target || target.status !== 'done' || !target.result?.label_error || !segments?.length) return
  const previous = target.result
  setFile({ isTranscribing: true, notice: null, activeId: target.id })
  mapFileItems((items) =>
    items.map((item) =>
      item.id === target.id ? { ...item, status: 'transcribing', labeling: true } : item,
    ),
  )
  try {
    const result = await relabelTranscription(target.path, segments, previous.audio_secs)
    mapFileItems((items) =>
      items.map((item) =>
        item.id === target.id
          ? { ...item, status: 'done', result, labeling: false }
          : item,
      ),
    )
  } catch (error: unknown) {
    const message = error instanceof Error ? error.message : String(error)
    mapFileItems((items) =>
      items.map((item) =>
        item.id === target.id
          ? {
              ...item,
              status: 'done',
              labeling: false,
              result: { ...previous, label_error: message },
            }
          : item,
      ),
    )
  } finally {
    setFile({ activeId: null, isTranscribing: false })
  }
}

function clearFileCompleted() {
  mapFileItems((items) => items.filter((item) => item.status !== 'done' && item.status !== 'error'))
}

export function useFileQueue() {
  const snapshot = useSyncExternalStore(fileEmitter.subscribe, () => fileState)
  return useMemo(
    () => ({
      ...snapshot,
      queuedCount: snapshot.items.filter((item) => item.status === 'queued').length,
      completedCount: snapshot.items.filter(
        (item) => item.status === 'done' || item.status === 'error',
      ).length,
      busy: snapshot.isPicking || snapshot.isTranscribing,
      stagePaths: stageFilePaths,
      browse: browseFiles,
      remove: removeFileItem,
      setItemLabels: setFileItemLabels,
      transcribeAll: transcribeFileQueue,
      retry: retryFileItem,
      retryLabels: retryFileLabels,
      clearCompleted: clearFileCompleted,
      setNotice: (notice: string | null) => setFile({ notice }),
    }),
    [snapshot],
  )
}

// ── URL queue ─────────────────────────────────────────────────────────

export const MAX_URLS = 10
export const URL_AUDIO_EXTENSIONS = ['wav', 'mp3', 'm4a', 'ogg', 'mp4', 'aac', 'flac'] as const

export type UrlQueueStatus = 'queued' | 'active' | 'done' | 'error'

export type UrlQueueItem = {
  id: string
  url: string
  status: UrlQueueStatus
  labeling: boolean
  wantLabels: boolean
  result?: FileTranscriptionResult
  message?: string
}

type UrlSnapshot = {
  items: UrlQueueItem[]
  isTranscribing: boolean
  notice: string | null
}

const urlNewId = () =>
  globalThis.crypto?.randomUUID?.() ?? `url-${Date.now()}-${Math.floor(Math.random() * 1e6)}`

const getUrlError = (candidate: string): string | null => {
  let parsed: URL
  try {
    parsed = new URL(candidate)
  } catch {
    return 'Enter a valid http(s) URL.'
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    return 'Enter a valid http(s) URL.'
  }
  const ext = parsed.pathname.split('.').pop()?.toLowerCase().split(/[?#]/)[0] ?? ''
  if (!(URL_AUDIO_EXTENSIONS as readonly string[]).includes(ext)) {
    return `URL must end in a supported audio type — use one of: ${URL_AUDIO_EXTENSIONS.join(', ')}`
  }
  return null
}

const splitCandidates = (raw: string): string[] =>
  raw
    .split(/[\s,]+/)
    .map((part) => part.trim())
    .filter((part) => part.length > 0)

let urlState: UrlSnapshot = { items: [], isTranscribing: false, notice: null }
const urlEmitter = createEmitter()

function setUrl(next: Partial<UrlSnapshot> | ((s: UrlSnapshot) => UrlSnapshot)) {
  urlState = typeof next === 'function' ? next(urlState) : { ...urlState, ...next }
  urlEmitter.emit()
}

function mapUrlItems(map: (items: UrlQueueItem[]) => UrlQueueItem[]) {
  setUrl((s) => ({ ...s, items: map(s.items) }))
}

/** Stages raw input text; returns how many URLs were added (for input clearing). */
function addUrlCandidates(input: string): number {
  const candidates = splitCandidates(input)
  if (candidates.length === 0) {
    setUrl({ notice: 'Paste a URL first.' })
    return 0
  }
  if (urlState.items.length >= MAX_URLS) {
    setUrl({ notice: `Queue is capped at ${MAX_URLS} URLs. Remove one to add another.` })
    return 0
  }
  const known = new Set(urlState.items.map((item) => item.url))
  const fresh: string[] = []
  let invalidCount = 0
  let firstInvalid: string | null = null
  for (const candidate of candidates) {
    if (known.has(candidate)) continue
    const err = getUrlError(candidate)
    if (err) {
      invalidCount += 1
      if (!firstInvalid) firstInvalid = err
      continue
    }
    known.add(candidate)
    fresh.push(candidate)
  }
  const available = MAX_URLS - urlState.items.length
  const capped = fresh.length > available
  const toAdd = fresh.slice(0, available)
  if (toAdd.length > 0) {
    const staged = toAdd.map((url) => ({ id: urlNewId(), url, status: 'queued' as const, labeling: false, wantLabels: false }))
    setUrl((s) => ({ ...s, items: [...s.items, ...staged] }))
  }
  if (capped) {
    setUrl({ notice: `Queue is capped at ${MAX_URLS} URLs. Only the first ${available} were added.` })
  } else if (invalidCount > 0) {
    setUrl({
      notice:
        candidates.length === 1 && firstInvalid
          ? firstInvalid
          : `Skipped ${invalidCount} invalid ${invalidCount === 1 ? 'URL' : 'URLs'}. ${firstInvalid ?? ''}`.trim(),
    })
  } else if (toAdd.length === 0) {
    setUrl({ notice: 'Those URLs are already in the queue.' })
  } else {
    setUrl({ notice: null })
  }
  return toAdd.length
}

function removeUrlItem(id: string) {
  mapUrlItems((items) => items.filter((item) => item.id !== id))
}

function setUrlItemLabels(id: string, value: boolean) {
  mapUrlItems((items) =>
    items.map((item) => (item.id === id ? { ...item, wantLabels: value } : item)),
  )
}

async function transcribeUrlQueue() {
  if (urlState.isTranscribing) return
  setUrl({ isTranscribing: true, notice: null })
  // Drain loop (not a one-shot snapshot): URLs staged mid-run are picked
  // up in the next pass, so the user never presses Transcribe twice.
  for (;;) {
    const targets = urlState.items.filter((item) => item.status === 'queued')
    if (targets.length === 0) break
    for (const target of targets) {
      mapUrlItems((items) =>
        items.map((item) =>
          item.id === target.id ? { ...item, status: 'active', labeling: false } : item,
        ),
      )
      try {
        // react-doctor-disable-next-line react-doctor/async-await-in-loop -- sequential by design: whisper-cli is single-flight; parallel runs contend CPU/VRAM
        const result = await transcribeAudioUrl(target.url, target.wantLabels)
        mapUrlItems((items) =>
          items.map((item) =>
            item.id === target.id ? { ...item, status: 'done', result, labeling: false } : item,
          ),
        )
      } catch (e: unknown) {
        const message = e instanceof Error ? e.message : String(e)
        mapUrlItems((items) =>
          items.map((item) =>
            item.id === target.id
              ? { ...item, status: 'error', message, labeling: false }
              : item,
          ),
        )
      }
    }
  }
  setUrl({ isTranscribing: false })
}

// Full re-run for failed items AND for done items whose labels failed:
// the staged download is deleted after each attempt, so a labels-only
// retry is impossible here (unlike the file tab, which reuses its path).
async function retryUrlItem(id: string) {
  if (urlState.isTranscribing) return
  const target = urlState.items.find((item) => item.id === id)
  const isLabelRetry =
    target?.status === 'done' && !!target.result?.label_error
  if (!target || (target.status !== 'error' && !isLabelRetry)) return
  setUrl({ isTranscribing: true, notice: null })
  mapUrlItems((items) =>
    items.map((item) =>
      item.id === id
        ? { ...item, status: 'active', message: undefined, labeling: false }
        : item,
    ),
  )
  try {
      const result = await transcribeAudioUrl(target.url, target.wantLabels)
    mapUrlItems((items) =>
      items.map((item) =>
        item.id === id
          ? { ...item, status: 'done', result, message: undefined, labeling: false }
          : item,
      ),
    )
  } catch (e: unknown) {
    const message = e instanceof Error ? e.message : String(e)
    mapUrlItems((items) =>
      items.map((item) =>
        item.id === id ? { ...item, status: 'error', message, labeling: false } : item,
      ),
    )
  } finally {
    setUrl({ isTranscribing: false })
  }
}

function clearUrlCompleted() {
  mapUrlItems((items) => items.filter((item) => item.status !== 'done' && item.status !== 'error'))
}

export function useUrlQueue() {
  const snapshot = useSyncExternalStore(urlEmitter.subscribe, () => urlState)
  return useMemo(
    () => ({
      ...snapshot,
      queuedCount: snapshot.items.filter((item) => item.status === 'queued').length,
      completedCount: snapshot.items.filter(
        (item) => item.status === 'done' || item.status === 'error',
      ).length,
      add: addUrlCandidates,
      remove: removeUrlItem,
      setItemLabels: setUrlItemLabels,
      transcribeAll: transcribeUrlQueue,
      retry: retryUrlItem,
      clearCompleted: clearUrlCompleted,
      setNotice: (notice: string | null) => setUrl({ notice }),
    }),
    [snapshot],
  )
}

// ── Shared labels-readiness hook ──────────────────────────────────────

/** True once the diarization weights exist on disk. Both tabs gate their
 * per-item labels switches on this; extracted so the effect lives once.
 * Off/false by default (weights absent, browser dev, or check failed). */
export function useLabelsReady(): boolean {
  const [ready, setReady] = useState(false)
  useEffect(() => {
    let cancelled = false
    void diarizationModelStatus()
      .then((value) => {
        if (!cancelled) setReady(value)
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [])
  return ready
}

// ── Shared progress dispatcher (app lifetime) ─────────────────────────

let dispatcherStarted = false

/** Starts the single progress subscription; safe to call from every mount
 * (first call wins, later calls are no-ops). Events route by `source` so
 * concurrent tab runs never cross-talk. No teardown: app-lifetime by design.
 */
export function ensureProgressDispatcher() {
  if (dispatcherStarted || !isTauri()) return
  dispatcherStarted = true
  void listenTranscribeProgress((progress: TranscribeProgress) => {
    if (progress.source === 'file') {
      mapFileItems((items) =>
        items.map((item) =>
          item.status === 'transcribing'
            ? progress.status === 'labeling'
              ? { ...item, labeling: true }
              : { ...item, chunk: progress.chunk, chunks: progress.chunks, labeling: false }
            : item,
        ),
      )
    } else if (progress.source === 'url') {
      mapUrlItems((items) =>
        items.map((item) =>
          item.status === 'active' ? { ...item, labeling: progress.status === 'labeling' } : item,
        ),
      )
    }
  })
}
