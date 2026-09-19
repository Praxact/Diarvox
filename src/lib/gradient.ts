import Color from 'color'

/** Corner glow order: bottom-left, top-right, bottom-right, top-left. */
export type GradientColors = [string, string, string, string]

export type GradientMode = 'solid' | 'gradient'

export const DEFAULT_GRADIENT_COLORS: GradientColors = ['#00ccb1', '#7b61ff', '#ffc414', '#1ca0fb']

export const DEFAULT_GRADIENT_MODE: GradientMode = 'solid'

export const DEFAULT_SOLID_COLOR = '#858585'

const GRADIENT_BASE = '#141316'

function sanitizeHex(hex: string, fallback: string): string {
  try {
    return Color(hex).hex()
  } catch {
    return fallback
  }
}

/** Valid opaque hex or the solid default — a typo must not blank the frame. */
export function sanitizeSolidColor(hex: string): string {
  return sanitizeHex(hex, DEFAULT_SOLID_COLOR)
}

/**
 * Builds the four-corner glow background. Inline style (not a Tailwind class):
 * user-picked hexes can't be statically scanned, so no `bg-[...]` utility
 * would ever be generated for them.
 */
export function buildGradientBackground(colors: readonly string[]): string {
  const [c1, c2, c3, c4] = DEFAULT_GRADIENT_COLORS.map((fallback, i) =>
    sanitizeHex(colors[i] ?? fallback, fallback),
  )
  return (
    `radial-gradient(circle farthest-side at 0 100%, ${c1}, transparent), ` +
    `radial-gradient(circle farthest-side at 100% 0, ${c2}, transparent), ` +
    `radial-gradient(circle farthest-side at 100% 100%, ${c3}, transparent), ` +
    `radial-gradient(circle farthest-side at 0 0, ${c4}, ${GRADIENT_BASE})`
  )
}
