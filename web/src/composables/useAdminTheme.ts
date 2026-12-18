// web/src/composables/useAdminTheme.ts
import { ref, computed, watch, type Ref } from 'vue'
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
import { generateAdminPalette, surfaceRelativeTokens } from '@/utils/admin-palette'
import { kindColours } from '@/utils/kind-colours'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { getUserPreferences } from '@/api/client'
import {
  markUserPreferenceEdited,
  PreferenceWriteSupersededError,
  hasPendingUserPreferences,
  queueUserPreferencePatch,
  userPreferenceRevision,
} from '@/settings/userPreferenceWriter'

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

interface ConfirmedPreference { value: unknown; stored: string | null }
const confirmedByKey = new Map<string, ConfirmedPreference>()
const ADMIN_PREF_KEYS = [
  STORAGE_KEYS.ADMIN_THEME_SEED,
  STORAGE_KEYS.ADMIN_THEME_MODE,
  STORAGE_KEYS.ADMIN_RAIL_STYLE,
  STORAGE_KEYS.ADMIN_FONT_DISPLAY,
  STORAGE_KEYS.ADMIN_BG_PRESET,
  STORAGE_KEYS.ADMIN_REDUCE_MOTION,
  STORAGE_KEYS.ADMIN_CONTRAST,
  STORAGE_KEYS.ADMIN_FOCUS_RING,
] as const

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
  // Native controls (checkboxes, radios, selects, date pickers, scrollbars)
  // draw in the document's colour scheme. Follow the resolved admin mode,
  // including an explicit preference that differs from the OS.
  html.style.setProperty('color-scheme', resolvedMode.value)

  const pair = generateAdminPalette(seed.value)
  const palette = resolvedMode.value === 'dark' ? pair.dark : pair.light

  for (const name of ADMIN_TOKEN_NAMES) {
    html.style.setProperty(`--${name}`, palette[name])
  }

  // Background preset override: replaces the seed-derived neutrals on
  // bg, surface, and border with curated values. Accent + status stay
  // seed-driven; mode (light/dark) picks which triple in the preset.
  // The tint and the control border are drawn relative to these
  // neutrals, so they are derived again from the preset's.
  const preset = BG_PRESETS[bgPreset.value]
  if (preset) {
    const triple = resolvedMode.value === 'dark' ? preset.dark : preset.light
    html.style.setProperty('--admin-bg', triple.bg)
    html.style.setProperty('--admin-surface', triple.surface)
    html.style.setProperty('--admin-border', triple.border)
    const derived = surfaceRelativeTokens(resolvedMode.value, { accent: palette['admin-accent'], muted: palette['admin-muted'] }, triple)
    for (const [name, value] of Object.entries(derived)) {
      html.style.setProperty(`--${name}`, value)
    }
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

  // Tag kind colours come from the default seed, so they stay the same
  // under every seed, background preset and contrast setting.
  for (const [hue, colour] of Object.entries(kindColours(resolvedMode.value))) {
    html.style.setProperty(`--kind-${hue}-fill`, colour.fill)
    html.style.setProperty(`--kind-${hue}-ink`, colour.ink)
    html.style.setProperty(`--kind-${hue}-line`, colour.line)
  }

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

function persist<T>(target: Ref<T>, key: string, next: T, value: string): Promise<void> {
  if (!confirmedByKey.has(key)) {
    confirmedByKey.set(key, {
      value: target.value,
      stored: typeof localStorage === 'undefined' ? null : localStorage.getItem(key),
    })
  }
  target.value = next
  if (typeof localStorage !== 'undefined') localStorage.setItem(key, value)

  const result = queueUserPreferencePatch(key, value)
  void result.then(
    () => { confirmedByKey.set(key, { value: next, stored: value }) },
    (error: unknown) => {
      if (!Object.is(target.value, next)) return
      const confirmed = confirmedByKey.get(key)!
      target.value = confirmed.value as T
      if (typeof localStorage !== 'undefined') {
        if (confirmed.stored === null) localStorage.removeItem(key)
        else localStorage.setItem(key, confirmed.stored)
      }
      if (!(error instanceof PreferenceWriteSupersededError)) {
        console.warn('[useAdminTheme] failed to save preference:', error)
      }
    },
  )
  return result
}

/**
 * Pull the saved theme prefs from the backend and apply any newer values
 * to the singleton state + localStorage. Silently swallows errors — if
 * the user is not logged in (401) we keep using localStorage values.
 */
export async function syncAdminThemeFromApi(): Promise<void> {
  const hydration = new Map(ADMIN_PREF_KEYS.map(key => [key, {
    revision: userPreferenceRevision(key),
    pending: hasPendingUserPreferences([key]),
  }]))
  const canHydrate = (key: string) => {
    const start = hydration.get(key as typeof ADMIN_PREF_KEYS[number])!
    return !start.pending && userPreferenceRevision(key) === start.revision
  }
  const hydrate = <T>(key: string, target: Ref<T>, value: T) => {
    target.value = value
    localStorage.setItem(key, String(value))
    confirmedByKey.set(key, { value, stored: String(value) })
  }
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
  {
    const seedHex = prefs[STORAGE_KEYS.ADMIN_THEME_SEED]
    if (canHydrate(STORAGE_KEYS.ADMIN_THEME_SEED) && seedHex && /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(seedHex)) {
      hydrate(STORAGE_KEYS.ADMIN_THEME_SEED, seed, seedHex)
    }
    const apiMode = prefs[STORAGE_KEYS.ADMIN_THEME_MODE]
    if (canHydrate(STORAGE_KEYS.ADMIN_THEME_MODE) && (apiMode === 'auto' || apiMode === 'light' || apiMode === 'dark')) {
      hydrate(STORAGE_KEYS.ADMIN_THEME_MODE, mode, apiMode)
    }
    const apiRail = prefs[STORAGE_KEYS.ADMIN_RAIL_STYLE]
    if (canHydrate(STORAGE_KEYS.ADMIN_RAIL_STYLE) && (apiRail === 'dark' || apiRail === 'follow')) {
      hydrate(STORAGE_KEYS.ADMIN_RAIL_STYLE, railStyle, apiRail)
    }
    const apiFont = prefs[STORAGE_KEYS.ADMIN_FONT_DISPLAY]
    if (canHydrate(STORAGE_KEYS.ADMIN_FONT_DISPLAY) && (apiFont === 'serif' || apiFont === 'sans')) {
      hydrate(STORAGE_KEYS.ADMIN_FONT_DISPLAY, fontDisplay, apiFont)
    }
    const apiBg = prefs[STORAGE_KEYS.ADMIN_BG_PRESET]
    if (canHydrate(STORAGE_KEYS.ADMIN_BG_PRESET) && (apiBg === 'auto' || apiBg === 'paper' || apiBg === 'slate' || apiBg === 'white' || apiBg === 'sepia')) {
      hydrate(STORAGE_KEYS.ADMIN_BG_PRESET, bgPreset, apiBg)
    }
    const apiReduceMotion = prefs[STORAGE_KEYS.ADMIN_REDUCE_MOTION]
    if (canHydrate(STORAGE_KEYS.ADMIN_REDUCE_MOTION) && (apiReduceMotion === 'auto' || apiReduceMotion === 'on' || apiReduceMotion === 'off')) {
      hydrate(STORAGE_KEYS.ADMIN_REDUCE_MOTION, reduceMotionPref, apiReduceMotion)
    }
    const apiContrast = prefs[STORAGE_KEYS.ADMIN_CONTRAST]
    if (canHydrate(STORAGE_KEYS.ADMIN_CONTRAST) && (apiContrast === 'normal' || apiContrast === 'high')) {
      hydrate(STORAGE_KEYS.ADMIN_CONTRAST, contrast, apiContrast)
    }
    const apiFocusRing = prefs[STORAGE_KEYS.ADMIN_FOCUS_RING]
    if (canHydrate(STORAGE_KEYS.ADMIN_FOCUS_RING) && (apiFocusRing === 'default' || apiFocusRing === 'strong')) {
      hydrate(STORAGE_KEYS.ADMIN_FOCUS_RING, focusRing, apiFocusRing)
    }
  }
}

// --- Public API ---

export function useAdminTheme() {
  // Re-subscribe on each call so test mocks installed after module load are picked up.
  // In production all calls return the same singleton mq object, so the guard in
  // subscribeMatchMedia prevents duplicate listeners.
  subscribeMatchMedia()

  function previewSeed(hex: string) {
    if (/^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(hex)) {
      markUserPreferenceEdited(STORAGE_KEYS.ADMIN_THEME_SEED)
      seed.value = hex
    }
  }

  function setSeed(hex: string) {
    if (!/^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(hex)) {
      console.warn(`[useAdminTheme] invalid hex "${hex}", ignoring`)
      return undefined
    }
    return persist(seed, STORAGE_KEYS.ADMIN_THEME_SEED, hex, hex)
  }

  function setMode(m: AdminThemeMode) {
    return persist(mode, STORAGE_KEYS.ADMIN_THEME_MODE, m, m)
  }

  function setRailStyle(s: AdminRailStyle) {
    return persist(railStyle, STORAGE_KEYS.ADMIN_RAIL_STYLE, s, s)
  }

  function setFontDisplay(f: AdminFontDisplay) {
    return persist(fontDisplay, STORAGE_KEYS.ADMIN_FONT_DISPLAY, f, f)
  }

  function setBgPreset(p: AdminBgPreset) {
    return persist(bgPreset, STORAGE_KEYS.ADMIN_BG_PRESET, p, p)
  }

  function setReduceMotion(p: AdminReduceMotion) {
    return persist(reduceMotionPref, STORAGE_KEYS.ADMIN_REDUCE_MOTION, p, p)
  }

  function setContrast(c: AdminContrast) {
    return persist(contrast, STORAGE_KEYS.ADMIN_CONTRAST, c, c)
  }

  function setFocusRing(f: AdminFocusRing) {
    return persist(focusRing, STORAGE_KEYS.ADMIN_FOCUS_RING, f, f)
  }

  function resetToDefaults() {
    const result = Promise.all([
      setSeed(DEFAULT_SEED),
      setMode('auto'),
      setRailStyle('dark'),
      setFontDisplay(DEFAULT_FONT_DISPLAY),
      setBgPreset(DEFAULT_BG_PRESET),
      setReduceMotion('auto'),
      setContrast(DEFAULT_CONTRAST),
      setFocusRing(DEFAULT_FOCUS_RING),
    ]).then(() => undefined)
    // Legacy callers use reset as a fire-and-forget action.
    void result.catch(() => {})
    return result
  }

  return {
    seed, mode, resolvedMode, railStyle, fontDisplay, bgPreset,
    reduceMotion: reduceMotionPref, contrast, focusRing,
    previewSeed, setSeed, setMode, setRailStyle, setFontDisplay, setBgPreset,
    setReduceMotion, setContrast, setFocusRing, resetToDefaults,
  }
}
