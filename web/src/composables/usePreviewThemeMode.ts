import { watch, type Ref } from 'vue'
import { useAdminTheme } from './useAdminTheme'

/**
 * Seed admin picker preview `<iframe>`s to the admin's light/dark mode.
 *
 * The style/card/hero/section picker previews are server-rendered without a
 * `data-theme`, so they default to the theme's LIGHT render — a wall of white
 * tiles in admin dark mode. They run no scripts of their own (sandbox), so the
 * parent (same-origin) sets `data-theme` directly on each iframe document. This
 * mirrors the theme editor's `syncPreviewMode`.
 *
 * Usage: put a template ref on the gallery container and pass it as `root`, then
 * wire `@load="onPreviewLoad"` on each preview iframe. The watcher re-seeds every
 * already-loaded frame when the admin flips light/dark.
 */
export function usePreviewThemeMode(root: Ref<HTMLElement | null>) {
  const { resolvedMode } = useAdminTheme()

  function apply(frame: HTMLIFrameElement | null) {
    try {
      frame?.contentDocument?.documentElement.setAttribute('data-theme', resolvedMode.value)
    } catch {
      /* iframe not ready / cross-origin */
    }
  }

  function onPreviewLoad(e: Event) {
    apply(e.target as HTMLIFrameElement)
  }

  // Re-seed loaded previews when the admin mode changes.
  watch(resolvedMode, () => {
    root.value?.querySelectorAll<HTMLIFrameElement>('iframe').forEach(apply)
  })

  return { onPreviewLoad }
}
