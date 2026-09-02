import { triggerBuild } from '@/api/client'

/** A burst of commits on site-rendering keys yields one build. */
export const REBUILD_DEBOUNCE_MS = 1500

let timer: ReturnType<typeof setTimeout> | null = null

export function scheduleRebuild(): void {
  if (timer) clearTimeout(timer)
  timer = setTimeout(() => {
    timer = null
    // A failed build is reported by the build page; a settings row has nothing to add.
    void triggerBuild().catch(() => {})
  }, REBUILD_DEBOUNCE_MS)
}
