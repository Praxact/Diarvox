// Feature flags — single source of truth for gating product surface.
// Flip a flag to `false` to restore the full experience. Frontend-only:
// the Rust backend intentionally knows nothing about these.

export const FEATURES = {
  /** Local-only transcription: hide the Whisper provider picker and force
   *  `local`. Model selection keeps working. */
  localOnlyTranscription: false,
} as const;
