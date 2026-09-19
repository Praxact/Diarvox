import * as React from "react"

// Sidebar-only breakpoint (the Visualizer card answers to Tailwind's `md:`, not this).
const SIDEBAR_BREAKPOINT = 768

export function useIsMobile() {
  // Initial value computed during render (not in an effect) so the first
  // paint already reflects the viewport — no cascading render pass.
  const [isMobile, setIsMobile] = React.useState<boolean>(
    () => typeof window !== "undefined" && window.innerWidth < SIDEBAR_BREAKPOINT
  )

  React.useEffect(() => {
    const mql = window.matchMedia(`(max-width: ${SIDEBAR_BREAKPOINT - 1}px)`)
    const onChange = () => {
      setIsMobile(window.innerWidth < SIDEBAR_BREAKPOINT)
    }
    mql.addEventListener("change", onChange)
    return () => mql.removeEventListener("change", onChange)
  }, [])

  return isMobile
}
