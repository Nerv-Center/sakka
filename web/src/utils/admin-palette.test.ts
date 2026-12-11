// web/src/utils/admin-palette.test.ts
import { describe, it, expect } from 'vitest'
import { generateAdminPalette, contrastRatio } from './admin-palette'
import { ADMIN_TOKEN_NAMES, DEFAULT_SEED, HIGH_CONTRAST_PALETTE, RAIL_BG_DARK, STATUS_DANGER } from './admin-tokens'

describe('generateAdminPalette', () => {
  it('returns both light and dark palettes', () => {
    const pair = generateAdminPalette(DEFAULT_SEED)
    expect(pair.light).toBeDefined()
    expect(pair.dark).toBeDefined()
  })

  it('produces every admin token key in each palette', () => {
    const pair = generateAdminPalette(DEFAULT_SEED)
    expect(Object.keys(pair.light).sort()).toEqual([...ADMIN_TOKEN_NAMES].sort())
    expect(Object.keys(pair.dark).sort()).toEqual([...ADMIN_TOKEN_NAMES].sort())
  })

  it('rail tokens are mode-independent constants', () => {
    const pair = generateAdminPalette(DEFAULT_SEED)
    expect(pair.light['admin-rail-bg']).toBe(RAIL_BG_DARK)
    expect(pair.dark['admin-rail-bg']).toBe(RAIL_BG_DARK)
  })

  it('status colors are mode-independent constants', () => {
    const pair = generateAdminPalette(DEFAULT_SEED)
    expect(pair.light['admin-danger']).toBe(STATUS_DANGER)
    expect(pair.dark['admin-danger']).toBe(STATUS_DANGER)
  })

  it('accent in light mode matches the seed input', () => {
    const pair = generateAdminPalette('#1e3d6f')
    // Allow case-insensitive comparison; generator may normalize
    expect(pair.light['admin-accent'].toLowerCase()).toBe('#1e3d6f')
  })

  it('different seeds produce different palettes', () => {
    const blue = generateAdminPalette('#1e3d6f')
    const red = generateAdminPalette('#a04848')
    expect(blue.light['admin-bg']).not.toBe(red.light['admin-bg'])
  })

  it('rejects invalid hex by throwing', () => {
    expect(() => generateAdminPalette('not-a-hex')).toThrow()
    expect(() => generateAdminPalette('#gg00gg')).toThrow()
    expect(() => generateAdminPalette('')).toThrow()
  })

  // --- WCAG AA contrast assertions ---

  const WCAG_AA_NORMAL = 4.5
  const WCAG_AA_LARGE = 3.0
  const TEST_SEEDS = [
    '#1e3d6f',  // cool blue (default)
    '#a04848',  // warm red
    '#888888',  // gray
    '#222222',  // near black
    '#eeeeee',  // near white
    '#ff0000',  // vivid red
    '#00ff00',  // neon green
    '#ffc0cb',  // pastel pink
  ]

  it.each(TEST_SEEDS)('light: admin-fg over admin-bg meets WCAG AA for seed %s', (seed) => {
    const palette = generateAdminPalette(seed).light
    const ratio = contrastRatio(palette['admin-fg'], palette['admin-bg'])
    expect(ratio).toBeGreaterThanOrEqual(WCAG_AA_NORMAL)
  })

  it.each(TEST_SEEDS)('dark: admin-fg over admin-bg meets WCAG AA for seed %s', (seed) => {
    const palette = generateAdminPalette(seed).dark
    const ratio = contrastRatio(palette['admin-fg'], palette['admin-bg'])
    expect(ratio).toBeGreaterThanOrEqual(WCAG_AA_NORMAL)
  })

  it.each(TEST_SEEDS)('light: admin-accent-fg over admin-accent meets WCAG AA for seed %s', (seed) => {
    const palette = generateAdminPalette(seed).light
    const ratio = contrastRatio(palette['admin-accent-fg'], palette['admin-accent'])
    expect(ratio).toBeGreaterThanOrEqual(WCAG_AA_NORMAL)
  })

  it.each(TEST_SEEDS)('light: admin-muted over admin-bg meets WCAG AA-large for seed %s', (seed) => {
    const palette = generateAdminPalette(seed).light
    const ratio = contrastRatio(palette['admin-muted'], palette['admin-bg'])
    expect(ratio).toBeGreaterThanOrEqual(WCAG_AA_LARGE)
  })

  // --- Dark accent tint ---
  // admin-accent-soft fills the active nav item, selected toggle-group items,
  // bar tracks, badges and icon tiles. In dark mode it must stand out from the
  // surface under it while the accent and muted text drawn on it stay legible.
  // Those two ratios multiply to the text's own contrast on the surface (about
  // 4.1:1 for the default accent), so the tint cannot reach 3:1 without making
  // its text unreadable: 1.3:1 keeps both, and matches the high-contrast dark
  // palette's own tint.
  const DARK_TINT_MIN = 1.3

  it.each(TEST_SEEDS)('dark: admin-accent-soft stands out from admin-surface for seed %s', (seed) => {
    const palette = generateAdminPalette(seed).dark
    expect(contrastRatio(palette['admin-accent-soft'], palette['admin-surface'])).toBeGreaterThanOrEqual(DARK_TINT_MIN)
    expect(contrastRatio(palette['admin-accent-soft'], palette['admin-bg'])).toBeGreaterThanOrEqual(DARK_TINT_MIN)
  })

  it.each(TEST_SEEDS)('dark: text on admin-accent-soft stays legible for seed %s', (seed) => {
    const palette = generateAdminPalette(seed).dark
    const tint = palette['admin-accent-soft']
    expect(contrastRatio(palette['admin-accent'], tint)).toBeGreaterThanOrEqual(WCAG_AA_LARGE)
    expect(contrastRatio(palette['admin-muted'], tint)).toBeGreaterThanOrEqual(WCAG_AA_LARGE)
    expect(contrastRatio(palette['admin-fg'], tint)).toBeGreaterThanOrEqual(WCAG_AA_NORMAL)
  })

  it('light: admin-accent-soft keeps its pale accent tint', () => {
    expect(generateAdminPalette(DEFAULT_SEED).light['admin-accent-soft']).toBe('#dfe8f6')
  })

  // --- Control border ---
  // Text inputs, and the off switch in dark mode, draw their boundary with
  // admin-control-border. In dark mode it keeps 3:1 against the page and the
  // surface the controls sit on.
  it.each(TEST_SEEDS)('dark: admin-control-border keeps 3:1 against bg and surface for seed %s', (seed) => {
    const palette = generateAdminPalette(seed).dark
    for (const under of ['admin-bg', 'admin-surface'] as const) {
      expect(contrastRatio(palette['admin-control-border'], palette[under]), under).toBeGreaterThanOrEqual(WCAG_AA_LARGE)
    }
  })

  it.each(TEST_SEEDS)('light: admin-control-border is the light border for seed %s', (seed) => {
    const palette = generateAdminPalette(seed).light
    expect(palette['admin-control-border']).toBe(palette['admin-border'])
  })

  // --- Status text ---
  // Badge text and the editor's status line use the status text tokens, at 4.5:1 or more on the page and the surface;
  // the high-contrast palette keeps its own 7:1 shades.
  const STATUS_TEXT_TOKENS = ['admin-warning-text', 'admin-success-text'] as const
  it.each(TEST_SEEDS)('status text keeps 4.5:1 against bg and surface in both modes for seed %s', (seed) => {
    const pair = generateAdminPalette(seed)
    for (const [mode, palette] of [['light', pair.light], ['dark', pair.dark]] as const) {
      for (const text of STATUS_TEXT_TOKENS) {
        for (const under of ['admin-bg', 'admin-surface'] as const) {
          expect(contrastRatio(palette[text], palette[under]), `${mode} ${text} on ${under}`).toBeGreaterThanOrEqual(WCAG_AA_NORMAL)
        }
      }
    }
  })

  it('high contrast: status text keeps 7:1 against the surface', () => {
    for (const palette of [HIGH_CONTRAST_PALETTE.light, HIGH_CONTRAST_PALETTE.dark]) {
      for (const text of STATUS_TEXT_TOKENS) {
        expect(contrastRatio(palette[text], palette['admin-surface']), text).toBeGreaterThanOrEqual(7)
      }
    }
  })

  it('high contrast: admin-control-border keeps 3:1 against the surface', () => {
    for (const palette of [HIGH_CONTRAST_PALETTE.light, HIGH_CONTRAST_PALETTE.dark]) {
      expect(contrastRatio(palette['admin-control-border'], palette['admin-surface'])).toBeGreaterThanOrEqual(WCAG_AA_LARGE)
    }
  })
})

describe('contrastRatio', () => {
  it('returns 21 for black on white (max)', () => {
    expect(contrastRatio('#000000', '#ffffff')).toBeCloseTo(21, 1)
  })

  it('returns 1 for identical colors (min)', () => {
    expect(contrastRatio('#888888', '#888888')).toBeCloseTo(1, 1)
  })

  it('order-independent (foreground vs background swap)', () => {
    const a = contrastRatio('#1e3d6f', '#ffffff')
    const b = contrastRatio('#ffffff', '#1e3d6f')
    expect(a).toBeCloseTo(b, 5)
  })
})
