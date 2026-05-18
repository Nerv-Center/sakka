// web/src/composables/useAdminTheme.ts
import { ref, computed, watch } from 'vue'
import {
  ADMIN_TOKEN_NAMES,
  DEFAULT_SEED,
  DEFAULT_FONT_DISPLAY,
  DEFAULT_BG_PRESET,
  DEFAULT_CONTRAST,
  DEFAULT_FOCUS_RING,
  BG_PRESETS,
  HIGH_CONTRAST_PALETTE,
  FONT_DISPLAY_SERIF,
  FONT_DISPLAY_SANS,
  type AdminThemeMode,
  type AdminRailStyle,
  type AdminFontDisplay,
  type AdminBgPreset,
  type AdminContrast,
  type AdminFocusRing,
} from '@/utils/admin-tokens'
import { generateAdminPalette } from '@/utils/admin-palette'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { getUserPreferences, updateUserPreferences } from '@/api/client'

// --- Module-level singleton state (same pattern as useEditorState) ---

const seed = ref<string>(loadSeed())
const mode = ref<AdminThemeMode>(loadMode())
const railStyle = ref<AdminRailStyle>(loadRailStyle())
const fontDisplay = ref<AdminFontDisplay>(loadFontDisplay())
const bgPreset = ref<AdminBgPreset>(loadBgPreset())
// 'auto' follows the OS prefers-reduced-motion media query; 'on'/'off'
// force the preference regardless of OS.
export type AdminReduceMotion = 'auto' | 'on' | 'off'
const reduceMotionPref = ref<AdminReduceMotion>(loadReduceMotion())
const contrast = ref<AdminContrast>(loadContrast())
const focusRing = ref<AdminFocusRing>(loadFocusRing())

const osPrefersDark = ref<boolean>(detectOSPrefersDark())

const resolvedMode = computed<'light' | 'dark'>(() => {
  if (mode.value === 'auto') return osPrefersDark.value ? 'dark' : 'light'
  return mode.value
})

// --- matchMedia subscription (single source for OS-following) ---

let mediaQuery: MediaQueryList | null = null
let mediaListener: ((e: MediaQueryListEvent) => void) | null = null

function detectOSPrefersDark(): boolean {
  if (typeof window === 'undefined' || !window.matchMedia) return false
  return window.matchMedia('(prefers-color-scheme: dark)').matches
}

function subscribeMatchMedia() {
  if (typeof window === 'undefined' || !window.matchMedia) return
  const mq = window.matchMedia('(prefers-color-scheme: dark)')
  // Re-subscribe when the matchMedia implementation changes (e.g. test mocks)
  if (mediaQuery === mq) return
  // Unsubscribe previous listener if any
  if (mediaQuery && mediaListener) {
    mediaQuery.removeEventListener('change', mediaListener)
  }
  mediaQuery = mq
  osPrefersDark.value = mq.matches
  mediaListener = (e) => { osPrefersDark.value = e.matches }
  mediaQuery.addEventListener('change', mediaListener)
}

// --- Storage I/O ---

function loadSeed(): string {
  if (typeof localStorage === 'undefined') return DEFAULT_SEED
  const raw = localStorage.getItem(STORAGE_KEYS.ADMIN_THEME_SEED)
  if (!raw) return DEFAULT_SEED
  if (!/^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(raw)) {
    console.warn(`[useAdminTheme] invalid stored seed "${raw}", falling back to default`)
    return DEFAULT_SEED
  }
  return raw
}

function loadMode(): AdminThemeMode {
  if (typeof localStorage === 'undefined') return 'auto'
  const raw = localStorage.getItem(STORAGE_KEYS.ADMIN_THEME_MODE)
  if (raw === 'light' || raw === 'dark' || raw === 'auto') return raw
  return 'auto'
}

function loadRailStyle(): AdminRailStyle {
  if (typeof localStorage === 'undefined') return 'dark'
  const raw = localStorage.getItem(STORAGE_KEYS.ADMIN_RAIL_STYLE)
  return raw === 'follow' ? 'follow' : 'dark'
}

function loadFontDisplay(): AdminFontDisplay {
  if (typeof localStorage === 'undefined') return DEFAULT_FONT_DISPLAY
  const raw = localStorage.getItem(STORAGE_KEYS.ADMIN_FONT_DISPLAY)
  return raw === 'sans' ? 'sans' : 'serif'
}

function loadBgPreset(): AdminBgPreset {
  if (typeof localStorage === 'undefined') return DEFAULT_BG_PRESET
  const raw = localStorage.getItem(STORAGE_KEYS.ADMIN_BG_PRESET)
  if (raw === 'paper' || raw === 'slate' || raw === 'white' || raw === 'sepia' || raw === 'auto') {
    return raw
  }
  return DEFAULT_BG_PRESET
}

function loadReduceMotion(): AdminReduceMotion {
  if (typeof localStorage === 'undefined') return 'auto'
  const raw = localStorage.getItem(STORAGE_KEYS.ADMIN_REDUCE_MOTION)
  return raw === 'on' || raw === 'off' ? raw : 'auto'
}

function loadContrast(): AdminContrast {
  if (typeof localStorage === 'undefined') return DEFAULT_CONTRAST
  const raw = localStorage.getItem(STORAGE_KEYS.ADMIN_CONTRAST)
  return raw === 'high' ? 'high' : 'normal'
}

function loadFocusRing(): AdminFocusRing {
  if (typeof localStorage === 'undefined') return DEFAULT_FOCUS_RING
  const raw = localStorage.getItem(STORAGE_KEYS.ADMIN_FOCUS_RING)
  return raw === 'strong' ? 'strong' : 'default'
}

function detectOSReduceMotion(): boolean {
  if (typeof window === 'undefined' || !window.matchMedia) return false
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches
}

const osPrefersReduceMotion = ref<boolean>(detectOSReduceMotion())

// Subscribe to OS-level changes so 'auto' mode keeps tracking.
let reduceMotionMql: MediaQueryList | null = null
function subscribeReduceMotion() {
  if (typeof window === 'undefined' || !window.matchMedia) return
  if (reduceMotionMql) return
  reduceMotionMql = window.matchMedia('(prefers-reduced-motion: reduce)')
  reduceMotionMql.addEventListener('change', (e) => { osPrefersReduceMotion.value = e.matches })
}
subscribeReduceMotion()

// --- DOM application ---

function applyPalette() {
  if (typeof document === 'undefined') return

  const html = document.documentElement
  html.setAttribute('data-admin-theme', resolvedMode.value)

  const pair = generateAdminPalette(seed.value)
  const palette = resolvedMode.value === 'dark' ? pair.dark : pair.light

  for (const name of ADMIN_TOKEN_NAMES) {
    html.style.setProperty(`--${name}`, palette[name])
  }

  // Background preset override: replaces the seed-derived neutrals on
  // bg, surface, and border with curated values. Accent + status stay
  // seed-driven; mode (light/dark) picks which triple in the preset.
  const preset = BG_PRESETS[bgPreset.value]
  if (preset) {
    const triple = resolvedMode.value === 'dark' ? preset.dark : preset.light
    html.style.setProperty('--admin-bg', triple.bg)
    html.style.setProperty('--admin-surface', triple.surface)
    html.style.setProperty('--admin-border', triple.border)
  }

  // Rail-style override: when 'follow', point rail tokens at fg/bg
  // (which flip with mode) instead of the always-dark constants.
  if (railStyle.value === 'follow') {
    html.style.setProperty('--admin-rail-bg', palette['admin-fg'])
    html.style.setProperty('--admin-rail-fg', palette['admin-bg'])
  }

  // Editorial-display font preference.
  html.style.setProperty(
    '--admin-font-display',
    fontDisplay.value === 'sans' ? FONT_DISPLAY_SANS : FONT_DISPLAY_SERIF,
  )

  // High-contrast: overrides everything above. WCAG AAA palette applied
  // wholesale for the resolved mode, ignoring seed/bg-preset/rail-style
  // since high-contrast users need predictable, validated colors.
  if (contrast.value === 'high') {
    const hc = resolvedMode.value === 'dark' ? HIGH_CONTRAST_PALETTE.dark : HIGH_CONTRAST_PALETTE.light
    for (const name of ADMIN_TOKEN_NAMES) {
      html.style.setProperty(`--${name}`, hc[name])
    }
    html.setAttribute('data-contrast', 'high')
  } else {
    html.removeAttribute('data-contrast')
  }

  // Focus-ring strength — drives a [data-focus-ring="strong"] attribute
  // that base.css uses to widen and brighten :focus-visible outlines.
  if (focusRing.value === 'strong') html.setAttribute('data-focus-ring', 'strong')
  else html.removeAttribute('data-focus-ring')

  // Reduced motion: 'auto' tracks the OS, 'on'/'off' force it. The
  // resolved value drives a [data-reduce-motion="true"] attribute on
  // <html> so CSS rules can disable transitions/animations.
  const reducedMotion =
    reduceMotionPref.value === 'on' ||
    (reduceMotionPref.value === 'auto' && osPrefersReduceMotion.value)
  if (reducedMotion) html.setAttribute('data-reduce-motion', 'true')
  else html.removeAttribute('data-reduce-motion')
}

// Re-apply whenever inputs change; flush:sync so DOM updates are immediate
watch([seed, mode, railStyle, osPrefersDark, fontDisplay, bgPreset, reduceMotionPref, osPrefersReduceMotion, contrast, focusRing], applyPalette, { immediate: true, flush: 'sync' })

// --- Backend persistence ---
//
// localStorage stays the source of truth at first paint (sync, no flash).
// On app boot we fire-and-forget syncAdminThemeFromApi() which reads the
// user_preferences API and updates the refs/localStorage if the server
// has values (e.g. user set them on another device). On every user
// change, queueApiSave debounces a write-through of the whole theme
// pref bundle so other devices pick it up next time they sync.
//
// API key set is identical to the localStorage keys for this composable
// (no rename needed — keys are already short and clear).
const API_KEY_MAP: Record<string, string> = {
  [STORAGE_KEYS.ADMIN_THEME_SEED]:   STORAGE_KEYS.ADMIN_THEME_SEED,
  [STORAGE_KEYS.ADMIN_THEME_MODE]:   STORAGE_KEYS.ADMIN_THEME_MODE,
  [STORAGE_KEYS.ADMIN_RAIL_STYLE]:   STORAGE_KEYS.ADMIN_RAIL_STYLE,
  [STORAGE_KEYS.ADMIN_FONT_DISPLAY]: STORAGE_KEYS.ADMIN_FONT_DISPLAY,
  [STORAGE_KEYS.ADMIN_BG_PRESET]:    STORAGE_KEYS.ADMIN_BG_PRESET,
  [STORAGE_KEYS.ADMIN_REDUCE_MOTION]: STORAGE_KEYS.ADMIN_REDUCE_MOTION,
  [STORAGE_KEYS.ADMIN_CONTRAST]: STORAGE_KEYS.ADMIN_CONTRAST,
  [STORAGE_KEYS.ADMIN_FOCUS_RING]: STORAGE_KEYS.ADMIN_FOCUS_RING,
}

let apiSaveTimer: ReturnType<typeof setTimeout> | null = null
let suppressApiSave = false

function queueApiSave() {
  if (suppressApiSave) return
  if (typeof localStorage === 'undefined') return
  if (apiSaveTimer) clearTimeout(apiSaveTimer)
  apiSaveTimer = setTimeout(() => {
    const prefs: Record<string, string> = {}
    for (const [lsKey, apiKey] of Object.entries(API_KEY_MAP)) {
      const val = localStorage.getItem(lsKey)
      if (val !== null) prefs[apiKey] = val
    }
    updateUserPreferences(prefs).catch((e) => {
      // 401 (no user / expired session), network, etc. — localStorage
      // values stand and we'll retry on the next change.
      console.warn('[useAdminTheme] failed to save preferences:', e)
    })
  }, 500)
}

// Watcher fires on every user-driven change. flush:'sync' so it runs
// while suppressApiSave is still true during syncAdminThemeFromApi —
// otherwise the default 'pre' flush defers the callback past the
// function's suppression window and we'd re-write the values we just
// fetched right back to the API.
watch([seed, mode, railStyle, fontDisplay, bgPreset, reduceMotionPref, contrast, focusRing], () => {
  queueApiSave()
}, { flush: 'sync' })

/**
 * Pull the saved theme prefs from the backend and apply any newer values
 * to the singleton state + localStorage. Silently swallows errors — if
 * the user is not logged in (401) we keep using localStorage values.
 */
export async function syncAdminThemeFromApi(): Promise<void> {
  let payload: { preferences: Record<string, string> }
  try {
    payload = await getUserPreferences()
  } catch {
    return
  }
  const prefs = payload?.preferences
  if (!prefs) return

  // Validate then assign unconditionally — Vue's reactivity already
  // no-ops ref assignments that don't change the value, so we don't
  // need a manual equality check. The localStorage.setItem is
  // idempotent and ensures the local cache always reflects the API
  // for keys the server returned.
  suppressApiSave = true
  try {
    const seedHex = prefs[STORAGE_KEYS.ADMIN_THEME_SEED]
    if (seedHex && /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(seedHex)) {
      seed.value = seedHex
      localStorage.setItem(STORAGE_KEYS.ADMIN_THEME_SEED, seedHex)
    }
    const apiMode = prefs[STORAGE_KEYS.ADMIN_THEME_MODE]
    if (apiMode === 'auto' || apiMode === 'light' || apiMode === 'dark') {
      mode.value = apiMode
      localStorage.setItem(STORAGE_KEYS.ADMIN_THEME_MODE, apiMode)
    }
    const apiRail = prefs[STORAGE_KEYS.ADMIN_RAIL_STYLE]
    if (apiRail === 'dark' || apiRail === 'follow') {
      railStyle.value = apiRail
      localStorage.setItem(STORAGE_KEYS.ADMIN_RAIL_STYLE, apiRail)
    }
    const apiFont = prefs[STORAGE_KEYS.ADMIN_FONT_DISPLAY]
    if (apiFont === 'serif' || apiFont === 'sans') {
      fontDisplay.value = apiFont
      localStorage.setItem(STORAGE_KEYS.ADMIN_FONT_DISPLAY, apiFont)
    }
    const apiBg = prefs[STORAGE_KEYS.ADMIN_BG_PRESET]
    if (apiBg === 'auto' || apiBg === 'paper' || apiBg === 'slate' || apiBg === 'white' || apiBg === 'sepia') {
      bgPreset.value = apiBg
      localStorage.setItem(STORAGE_KEYS.ADMIN_BG_PRESET, apiBg)
    }
    const apiReduceMotion = prefs[STORAGE_KEYS.ADMIN_REDUCE_MOTION]
    if (apiReduceMotion === 'auto' || apiReduceMotion === 'on' || apiReduceMotion === 'off') {
      reduceMotionPref.value = apiReduceMotion
      localStorage.setItem(STORAGE_KEYS.ADMIN_REDUCE_MOTION, apiReduceMotion)
    }
    const apiContrast = prefs[STORAGE_KEYS.ADMIN_CONTRAST]
    if (apiContrast === 'normal' || apiContrast === 'high') {
      contrast.value = apiContrast
      localStorage.setItem(STORAGE_KEYS.ADMIN_CONTRAST, apiContrast)
    }
    const apiFocusRing = prefs[STORAGE_KEYS.ADMIN_FOCUS_RING]
    if (apiFocusRing === 'default' || apiFocusRing === 'strong') {
      focusRing.value = apiFocusRing
      localStorage.setItem(STORAGE_KEYS.ADMIN_FOCUS_RING, apiFocusRing)
    }
  } finally {
    suppressApiSave = false
  }
}

// --- Public API ---

export function useAdminTheme() {
  // Re-subscribe on each call so test mocks installed after module load are picked up.
  // In production all calls return the same singleton mq object, so the guard in
  // subscribeMatchMedia prevents duplicate listeners.
  subscribeMatchMedia()

  function setSeed(hex: string) {
    if (!/^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(hex)) {
      console.warn(`[useAdminTheme] invalid hex "${hex}", ignoring`)
      return
    }
    seed.value = hex
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(STORAGE_KEYS.ADMIN_THEME_SEED, hex)
    }
  }

  function setMode(m: AdminThemeMode) {
    mode.value = m
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(STORAGE_KEYS.ADMIN_THEME_MODE, m)
    }
  }

  function setRailStyle(s: AdminRailStyle) {
    railStyle.value = s
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(STORAGE_KEYS.ADMIN_RAIL_STYLE, s)
    }
  }

  function setFontDisplay(f: AdminFontDisplay) {
    fontDisplay.value = f
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(STORAGE_KEYS.ADMIN_FONT_DISPLAY, f)
    }
  }

  function setBgPreset(p: AdminBgPreset) {
    bgPreset.value = p
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(STORAGE_KEYS.ADMIN_BG_PRESET, p)
    }
  }

  function setReduceMotion(p: AdminReduceMotion) {
    reduceMotionPref.value = p
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(STORAGE_KEYS.ADMIN_REDUCE_MOTION, p)
    }
  }

  function setContrast(c: AdminContrast) {
    contrast.value = c
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(STORAGE_KEYS.ADMIN_CONTRAST, c)
    }
  }

  function setFocusRing(f: AdminFocusRing) {
    focusRing.value = f
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(STORAGE_KEYS.ADMIN_FOCUS_RING, f)
    }
  }

  function resetToDefaults() {
    setSeed(DEFAULT_SEED)
    setMode('auto')
    setRailStyle('dark')
    setFontDisplay(DEFAULT_FONT_DISPLAY)
    setBgPreset(DEFAULT_BG_PRESET)
    setReduceMotion('auto')
    setContrast(DEFAULT_CONTRAST)
    setFocusRing(DEFAULT_FOCUS_RING)
  }

  return {
    seed, mode, resolvedMode, railStyle, fontDisplay, bgPreset,
    reduceMotion: reduceMotionPref, contrast, focusRing,
    setSeed, setMode, setRailStyle, setFontDisplay, setBgPreset,
    setReduceMotion, setContrast, setFocusRing, resetToDefaults,
  }
}
