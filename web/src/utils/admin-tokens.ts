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
  // Boundary of text inputs and the off switch; 3:1 against bg and surface in dark mode
  'admin-control-border',
  // Accent (derived from seed)
  'admin-accent',
  'admin-accent-soft',
  'admin-accent-fg',
  // Accent text on the page, the surface and accent fills, at 4.5:1 or more (per seed and background)
  'admin-accent-text',
  // Status (mode-independent constants)
  'admin-danger',
  'admin-warning',
  'admin-success',
  // Status text on the admin surfaces, at 4.5:1 or more (per mode)
  'admin-warning-text',
  'admin-success-text',
  'admin-danger-text',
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

/** Status text on the admin surfaces and on badge fills of its own colour. The status colours are about 2:1 (warning)
 *  and 2.8:1 (success) on white and 2.8:1 (danger) on the dark surface, under the 4.5:1 text needs, so light mode uses
 *  darker shades; dark mode uses the warning colour, a lighter green and a lighter red. */
export const STATUS_TEXT = {
  light: { warning: '#835e17', success: '#346d47', danger: '#964343' },
  dark: { warning: STATUS_WARNING, success: '#6fb382', danger: '#c57e7e' },
} as const

/** Default seed shipped to all users (Hokusai blue). */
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
  // Warm cream — matches the original hardcoded look.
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

/** Contrast mode. 'high' replaces the seed-derived palette with WCAG-AAA-
 *  oriented values (>=7:1 for body text) and overrides any bg preset. */
export type AdminContrast = 'normal' | 'high'
export const DEFAULT_CONTRAST: AdminContrast = 'normal'

/** Focus-ring strength. 'strong' widens and brightens :focus-visible
 *  outlines for keyboard users with low vision. */
export type AdminFocusRing = 'default' | 'strong'
export const DEFAULT_FOCUS_RING: AdminFocusRing = 'default'

/** High-contrast palette overrides applied wholesale when contrast='high'.
 *  Values chosen for >=7:1 text/bg contrast (AAA) and >=4.5:1 muted/bg. */
export const HIGH_CONTRAST_PALETTE: { light: AdminPalette; dark: AdminPalette } = {
  light: {
    'admin-bg':           '#ffffff',
    'admin-surface':      '#ffffff',
    'admin-rail-bg':      '#000000',
    'admin-rail-fg':      '#ffffff',
    'admin-fg':           '#000000',
    'admin-muted':        '#3a3a3a',
    'admin-border':       '#000000',
    'admin-control-border': '#000000',
    'admin-accent':       '#0050b0',
    'admin-accent-soft':  '#e6eef9',
    'admin-accent-fg':    '#ffffff',
    'admin-accent-text':  '#004597',
    'admin-danger':       '#a00020',
    'admin-warning':      '#6a4400',
    'admin-success':      '#1a5a20',
    'admin-warning-text': '#644000',
    'admin-success-text': '#18531e',
    'admin-danger-text':  '#8f001d',
  },
  dark: {
    'admin-bg':           '#000000',
    'admin-surface':      '#0a0a0a',
    'admin-rail-bg':      '#000000',
    'admin-rail-fg':      '#ffffff',
    'admin-fg':           '#ffffff',
    'admin-muted':        '#d0d0d0',
    'admin-border':       '#ffffff',
    'admin-control-border': '#ffffff',
    'admin-accent':       '#7fd5ff',
    'admin-accent-soft':  '#0e2738',
    'admin-accent-fg':    '#000000',
    'admin-accent-text':  '#7fd5ff',
    'admin-danger':       '#ff8585',
    'admin-warning':      '#ffd54f',
    'admin-success':      '#7fde90',
    'admin-warning-text': '#ffd54f',
    'admin-success-text': '#7fde90',
    'admin-danger-text':  '#ff8c8c',
  },
}
