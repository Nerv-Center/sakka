// web/src/composables/useAdminTheme.ts
import { ref, computed, watch } from 'vue'
import {
  ADMIN_TOKEN_NAMES,
  DEFAULT_SEED,
  DEFAULT_FONT_DISPLAY,
  FONT_DISPLAY_SERIF,
  FONT_DISPLAY_SANS,
  type AdminThemeMode,
  type AdminRailStyle,
  type AdminFontDisplay,
} from '@/utils/admin-tokens'
import { generateAdminPalette } from '@/utils/admin-palette'
import { STORAGE_KEYS } from '@/utils/storage-keys'

// --- Module-level singleton state (same pattern as useEditorState) ---

const seed = ref<string>(loadSeed())
const mode = ref<AdminThemeMode>(loadMode())
const railStyle = ref<AdminRailStyle>(loadRailStyle())
const fontDisplay = ref<AdminFontDisplay>(loadFontDisplay())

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
}

// Re-apply whenever inputs change; flush:sync so DOM updates are immediate
watch([seed, mode, railStyle, osPrefersDark, fontDisplay], applyPalette, { immediate: true, flush: 'sync' })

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

  function resetToDefaults() {
    setSeed(DEFAULT_SEED)
    setMode('auto')
    setRailStyle('dark')
    setFontDisplay(DEFAULT_FONT_DISPLAY)
  }

  return {
    seed, mode, resolvedMode, railStyle, fontDisplay,
    setSeed, setMode, setRailStyle, setFontDisplay, resetToDefaults,
  }
}
