"use client"

import { useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import Color from 'color'
import {
  ColorPicker,
  ColorPickerFormat,
  ColorPickerHue,
  ColorPickerSelection,
} from './color-picker'
import { TooltipTip } from '@/components/ui/tooltip'
import { cn } from '@/lib/utils'

const PANEL_WIDTH = 256
// Measured content: 144 pad + 16 hue + 32 readout + 2×16 gaps + 24 padding ≈ 248.
const PANEL_HEIGHT = 250

/**
 * Color swatch button that opens the full picker in a floating panel.
 * The panel is portaled to document.body with fixed positioning: the settings
 * page uses overflow-x-hidden (which clips in-flow absolute children), so a
 * local absolute panel would be cut off.
 * Parent stays in control: every pick flows out as #RRGGBB via onChange,
 * and external changes (hex input) flow back in via value.
 */
export function ColorSwatchPicker({
  value,
  onChange,
  label,
}: {
  value: string
  onChange: (hex: string) => void
  label: string
}) {
  const [open, setOpen] = useState(false)
  const [pos, setPos] = useState({ left: 0, top: 0 })
  const triggerRef = useRef<HTMLButtonElement>(null)
  // Hex input accepts free text — never feed garbage into Color(), it throws.
  const safeValue = useMemo(() => {
    try {
      return Color(value).hex()
    } catch {
      return '#000000'
    }
  }, [value])
  // onChange fires on mount and on every internal tweak: only forward real changes,
  // otherwise parent re-renders feed back into the picker in an endless loop.
  const lastSent = useRef(safeValue)
  useEffect(() => {
    lastSent.current = safeValue
  }, [safeValue])

  // A floating panel would detach from its trigger on scroll/resize — close it.
  useEffect(() => {
    if (!open) return
    const close = () => setOpen(false)
    window.addEventListener('scroll', close, true)
    window.addEventListener('resize', close)
    return () => {
      window.removeEventListener('scroll', close, true)
      window.removeEventListener('resize', close)
    }
  }, [open ])

  const handleToggle = () => {
    if (!open) {
      const rect = triggerRef.current?.getBoundingClientRect()
      if (rect) {
        const below = rect.bottom + 8
        const top =
          below + PANEL_HEIGHT > window.innerHeight
            ? Math.max(8, rect.top - PANEL_HEIGHT - 8)
            : below
        const left = Math.min(
          Math.max(8, rect.left),
          Math.max(8, window.innerWidth - PANEL_WIDTH - 8),
        )
        setPos({ left, top })
      }
    }
    setOpen((v) => !v)
  }

  return (
    <div className="shrink-0">
      <TooltipTip label={label}>
        <button
          ref={triggerRef}
          type="button"
          aria-label={label}
          aria-expanded={open}
          onClick={handleToggle}
          className={cn('h-9 w-9 rounded-md border', open && 'ring-2 ring-primary')}
          style={{ background: safeValue }}
        />
      </TooltipTip>
      {createPortal(
        <>
          {open && (
            <button
              type="button"
              aria-hidden
              tabIndex={-1}
              className="fixed inset-0 z-40 cursor-default border-0 bg-transparent p-0"
              onClick={() => setOpen(false)}
            />
          )}
          {/* Kept mounted while closed so the pad position and picker state
              survive close/reopen instead of resetting to top-left. */}
          <div
            hidden={!open}
            className="fixed z-50 rounded-lg border bg-popover p-3 shadow-lg"
            style={{ left: pos.left, top: pos.top, width: PANEL_WIDTH }}
          >
              <ColorPicker
                value={safeValue}
                onChange={([r, g, b]) => {
                  const hex = Color.rgb(r, g, b).hex()
                  if (hex !== lastSent.current) {
                    lastSent.current = hex
                    onChange(hex)
                  }
                }}
              >
                <ColorPickerSelection className="h-36 w-full" />
                <ColorPickerHue />
                <ColorPickerFormat />
              </ColorPicker>
            </div>
          </>,
          document.body
        )}
    </div>
  )
}

