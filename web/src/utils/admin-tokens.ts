// web/src/utils/admin-tokens.ts

/**
 * Single source of truth for admin theme tokens. Adding or removing a
 * token requires editing this list and downstream consumers (palette
 * generator, runtime applicator, UnoCSS config, CSS defaults) will
 * surface in type-checks.
 */
export const ADMIN_TOKEN_NAMES = [
  // Surfaces
  'admin-bg',
  'admin-surface',
  'admin-rail-bg',
  'admin-rail-fg',
  // Text
  'admin-fg',
  'admin-muted',
  // Borders
  'admin-border',
  // Accent (derived from seed)
  'admin-accent',
  'admin-accent-soft',
  'admin-accent-fg',
  // Status (mode-independent constants)
  'admin-danger',
  'admin-warning',
  'admin-success',
] as const

export type AdminTokenName = typeof ADMIN_TOKEN_NAMES[number]

export type AdminPalette = Record<AdminTokenName, string>

// --- Hardcoded constants that don't shift with the user's seed ---

/** Rail is always-dark by default. Override via 'admin-rail-style' = 'follow'. */
export const RAIL_BG_DARK = '#0d2240'
export const RAIL_FG_LIGHT = '#cdd6f4'

/** Status colors — same in light and dark mode so red == bad universally. */
export const STATUS_DANGER = '#a04848'
export const STATUS_WARNING = '#d4a64a'
export const STATUS_SUCCESS = '#5b9d6e'

/** Default seed shipped to all users (Hokusai blue, matches Phase 3 design). */
export const DEFAULT_SEED = '#1e3d6f'

/** Admin theme preference modes. */
export type AdminThemeMode = 'auto' | 'light' | 'dark'

/** Rail visual style preference. */
export type AdminRailStyle = 'dark' | 'follow'

/** Editorial-display font preference. Applied via --admin-font-display
 *  to the manuscript head title/dek, the rail logo, and the avatar. */
export type AdminFontDisplay = 'serif' | 'sans'
export const DEFAULT_FONT_DISPLAY: AdminFontDisplay = 'serif'
export const FONT_DISPLAY_SERIF =
  "'Source Serif 4', ui-serif, Georgia, serif"
export const FONT_DISPLAY_SANS =
  "ui-sans-serif, system-ui, -apple-system, 'Segoe UI', Inter, sans-serif"

/** Background-color preset. 'auto' keeps the seed-derived neutrals;
 *  the named presets override admin-bg, admin-surface, admin-border with
 *  curated values that work alongside any seed-driven accent. */
export type AdminBgPreset = 'auto' | 'paper' | 'slate' | 'white' | 'sepia'
export const DEFAULT_BG_PRESET: AdminBgPreset = 'auto'

interface BgTriple { bg: string; surface: string; border: string }
type BgPresetDef = { light: BgTriple; dark: BgTriple } | null

/** Triples for each preset. `null` means "do not override". */
export const BG_PRESETS: Record<AdminBgPreset, BgPresetDef> = {
  auto: null,
  // Warm cream — matches the original Phase 3 hardcoded look.
  paper: {
    light: { bg: '#fbfaf6', surface: '#ffffff', border: '#ece8db' },
    dark:  { bg: '#1c1815', surface: '#262019', border: '#352c24' },
  },
  // Cool neutral gray — modern, monitor-friendly.
  slate: {
    light: { bg: '#f6f7fa', surface: '#ffffff', border: '#e2e6ee' },
    dark:  { bg: '#11141a', surface: '#1a1f29', border: '#2a3142' },
  },
  // Pure / minimal.
  white: {
    light: { bg: '#ffffff', surface: '#fafafa', border: '#e8e8e8' },
    dark:  { bg: '#0a0a0a', surface: '#161616', border: '#2a2a2a' },
  },
  // Kindle-style sepia.
  sepia: {
    light: { bg: '#f4ecd8', surface: '#faf2dd', border: '#d8c9a6' },
    dark:  { bg: '#1a1612', surface: '#251f17', border: '#3a3122' },
  },
}
