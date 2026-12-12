// web/src/utils/admin-palette.ts
import { generatePalette } from './seed-palette'
import {
  type AdminPalette,
  RAIL_BG_DARK,
  RAIL_FG_LIGHT,
  STATUS_DANGER,
  STATUS_WARNING,
  STATUS_SUCCESS,
  STATUS_TEXT,
} from './admin-tokens'

export interface AdminPalettePair {
  light: AdminPalette
  dark: AdminPalette
}

const HEX_RE = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i

/**
 * Generate a full light + dark admin palette from a single seed hex.
 *
 * Wraps the existing generic generatePalette() and maps its output keys
 * to admin-prefixed names. Status colors and rail tokens are constants
 * that don't shift with the seed.
 *
 * Throws on invalid hex input.
 */
export function generateAdminPalette(seedHex: string): AdminPalettePair {
  if (!HEX_RE.test(seedHex)) {
    throw new Error(`Invalid hex color: ${seedHex}`)
  }

  // Normalize the seed to lowercase 6-digit hex so callers get a
  // canonical, round-trippable value back from admin-accent.
  const normalizedSeed = normalizeSeed(seedHex)
  const generic = generatePalette(normalizedSeed)
  return {
    light: mapToAdminTokens(generic.light, 'light', normalizedSeed),
    dark: mapToAdminTokens(generic.dark, 'dark', normalizedSeed),
  }
}

/**
 * Expand 3-digit shorthand (#rgb → #rrggbb) and lowercase.
 * The HEX_RE guard above ensures the input is already valid.
 */
function normalizeSeed(hex: string): string {
  let h = hex.slice(1)
  if (h.length === 3) h = h[0]! + h[0]! + h[1]! + h[1]! + h[2]! + h[2]!
  return '#' + h.toLowerCase()
}

function mapToAdminTokens(
  generic: Record<string, string>,
  mode: 'light' | 'dark',
  seedHex: string,
): AdminPalette {
  // The generic seed-palette produces: bg, fg, accent, muted, border,
  // card-bg, code-bg, code-border. It does NOT produce surface,
  // accent-soft, or accent-fg — we derive those here.
  //
  // For admin-accent in light mode we use the raw seed directly instead
  // of the clamped value from generatePalette(), which forces L into
  // [35, 55]. This preserves the "accent matches seed" contract while
  // still using the brightened variant in dark mode for legibility.
  const accent = mode === 'light' ? seedHex : generic['accent']!

  // accent-fg: pick the foreground color (black or white) with better
  // contrast against the accent swatch.
  const accentFg = contrastingFg(accent)

  // surface: one step above bg — in light mode the card-bg serves well;
  // in dark mode we use card-bg (slightly lighter than bg).
  const surface = generic['card-bg'] ?? generic['bg']!

  // muted: the generic muted is derived at L=40 in light and L=53 in dark;
  // surfaceRelativeTokens moves it where needed to keep 4.5:1 on the page,
  // the surface and the accent tint. The fallback to fg is a last resort.
  const muted = generic['muted'] ?? generic['fg']!

  const bg = generic['bg']!
  const border = generic['border'] ?? muted

  return {
    'admin-bg':          bg,
    'admin-surface':     surface,
    'admin-rail-bg':     RAIL_BG_DARK,
    'admin-rail-fg':     RAIL_FG_LIGHT,
    'admin-fg':          generic['fg']!,
    'admin-border':      border,
    'admin-accent':      accent,
    'admin-accent-fg':   accentFg,
    'admin-danger':      STATUS_DANGER,
    'admin-warning':     STATUS_WARNING,
    'admin-success':     STATUS_SUCCESS,
    'admin-warning-text': STATUS_TEXT[mode].warning,
    'admin-success-text': STATUS_TEXT[mode].success,
    'admin-danger-text': STATUS_TEXT[mode].danger,
    ...surfaceRelativeTokens(mode, { accent, muted }, { bg, surface, border }),
  }
}

/** Contrast the dark-mode accent tint keeps against the surface under it.
 *  Text drawn on the tint (accent labels, muted badge text) loses the same
 *  factor of contrast; admin-accent-text and admin-muted are lightened to make
 *  up for it, so a stronger tint would move them further from the accent and
 *  the muted colour. */
const DARK_TINT_CONTRAST = 1.3

/** Contrast a control's boundary keeps against what it sits on in dark mode
 *  (WCAG 1.4.11 non-text contrast). */
const CONTROL_BORDER_CONTRAST = 3

/** Contrast text keeps against what it sits on (WCAG 1.4.3). */
const TEXT_CONTRAST = 4.5

/** The share of the accent in the fill of accent badges, such as Scheduled in Badge.vue. */
const ACCENT_BADGE_FILL = 0.16

/** The page, surface and border colours a palette or background preset sets. */
export interface AdminNeutrals {
  bg: string
  surface: string
  border: string
}

/**
 * Tokens defined relative to the neutrals they sit on. A background preset
 * replaces the neutrals, so useAdminTheme derives these again from the preset.
 *
 * admin-accent-soft marks hover, selected and active items. In light mode it
 * is a pale tint of the accent, which reads on any light surface. In dark mode
 * it is the accent mixed into the surface until it stands out from it.
 *
 * admin-control-border outlines text inputs and, in dark mode, the off switch.
 * In light mode it is the border colour. In dark mode the border colour is too
 * close to the surface to show an empty input, so it is the darkest shade of
 * the surface that keeps 3:1 against the page and the surface.
 *
 * admin-accent-text is the accent, or the shade of it nearest to the accent
 * that keeps TEXT_CONTRAST on the page, the surface, the accent tint and
 * accent badge fills: darker in light mode, lighter in dark mode.
 *
 * admin-muted is the muted colour, or the shade of it nearest to it that keeps
 * TEXT_CONTRAST on the page, the surface and the accent tint, where grey
 * badges and table headers draw it.
 */
export function surfaceRelativeTokens(
  mode: 'light' | 'dark',
  { accent, muted }: { accent: string; muted: string },
  neutrals: AdminNeutrals,
): Pick<AdminPalette, 'admin-accent-soft' | 'admin-control-border' | 'admin-accent-text' | 'admin-muted'> {
  const accentSoft = mode === 'light' ? adjustLightness(accent, 92) : darkAccentTint(accent, neutrals.surface)
  const accentFills = [neutrals.bg, neutrals.surface].map(under => mixHex(accent, under, ACCENT_BADGE_FILL))
  return {
    'admin-accent-soft': accentSoft,
    'admin-control-border': mode === 'light' ? neutrals.border : darkControlBorder(neutrals),
    'admin-accent-text': textShade(accent, [neutrals.bg, neutrals.surface, accentSoft, ...accentFills], mode),
    'admin-muted': textShade(muted, [neutrals.bg, neutrals.surface, accentSoft], mode),
  }
}

/**
 * `color` if it keeps TEXT_CONTRAST against every colour in `under`;
 * otherwise the shade of it (same hue and saturation) nearest to it that
 * does, darker in light mode and lighter in dark mode.
 */
function textShade(color: string, under: string[], mode: 'light' | 'dark'): string {
  const reaches = (shade: string) => under.every(u => contrastRatio(shade, u) >= TEXT_CONTRAST)
  if (reaches(color)) return color
  let near = hexToHsl(color)[2] * 100
  let far = mode === 'light' ? 0 : 100
  for (let i = 0; i < 24; i++) {
    const mid = (near + far) / 2
    if (reaches(adjustLightness(color, mid))) far = mid
    else near = mid
  }
  return adjustLightness(color, far)
}

/**
 * The darkest shade of the surface (same hue and saturation) that keeps
 * CONTROL_BORDER_CONTRAST against the lighter of the page and the surface.
 */
function darkControlBorder({ bg, surface }: AdminNeutrals): string {
  const under = relativeLuminance(bg) > relativeLuminance(surface) ? bg : surface
  const reaches = (shade: string) =>
    relativeLuminance(shade) > relativeLuminance(under) && contrastRatio(shade, under) >= CONTROL_BORDER_CONTRAST
  let lo = 0
  let hi = 100
  for (let i = 0; i < 24; i++) {
    const mid = (lo + hi) / 2
    if (reaches(adjustLightness(surface, mid))) hi = mid
    else lo = mid
  }
  return adjustLightness(surface, hi)
}

/**
 * The least amount of `accent` mixed into `surface` (as CSS
 * `color-mix(in srgb, ...)` mixes) that reaches DARK_TINT_CONTRAST against it.
 */
function darkAccentTint(accent: string, surface: string): string {
  let lo = 0
  let hi = 1
  for (let i = 0; i < 24; i++) {
    const mid = (lo + hi) / 2
    if (contrastRatio(mixHex(accent, surface, mid), surface) >= DARK_TINT_CONTRAST) hi = mid
    else lo = mid
  }
  return mixHex(accent, surface, hi)
}

/** Mix `a` into `b` by `t` (0 to 1) per sRGB channel, as `color-mix(in srgb, a t, b)` does. */
export function mixHex(a: string, b: string, t: number): string {
  const ca = hexToRgb(a)
  const cb = hexToRgb(b)
  return '#' + ca
    .map((v, i) => Math.round(v * t + cb[i]! * (1 - t)).toString(16).padStart(2, '0'))
    .join('')
}

/**
 * Return black or white — whichever has more contrast against bgHex.
 * Used to auto-derive legible text color on the accent swatch.
 */
function contrastingFg(bgHex: string): string {
  return contrastRatio('#ffffff', bgHex) >= contrastRatio('#000000', bgHex)
    ? '#ffffff'
    : '#000000'
}

/**
 * Adjust only the HSL lightness of a hex color, clamping to [0, 100].
 * Hue and saturation are preserved.
 */
function adjustLightness(hex: string, targetL: number): string {
  const [h, s] = hexToHsl(hex)

  // hsl -> rgb with new lightness
  const nl = Math.min(Math.max(targetL / 100, 0), 1)
  if (s === 0) {
    const v = Math.round(nl * 255)
    return '#' + [v, v, v].map(x => x.toString(16).padStart(2, '0')).join('')
  }
  const hue2rgb = (p: number, q: number, t: number) => {
    if (t < 0) t += 1
    if (t > 1) t -= 1
    if (t < 1 / 6) return p + (q - p) * 6 * t
    if (t < 1 / 2) return q
    if (t < 2 / 3) return p + (q - p) * (2 / 3 - t) * 6
    return p
  }
  const q2 = nl < 0.5 ? nl * (1 + s) : nl + s - nl * s
  const p2 = 2 * nl - q2
  const out = [
    Math.round(hue2rgb(p2, q2, h + 1 / 3) * 255),
    Math.round(hue2rgb(p2, q2, h) * 255),
    Math.round(hue2rgb(p2, q2, h - 1 / 3) * 255),
  ]
  return '#' + out.map(x => Math.min(255, Math.max(0, x)).toString(16).padStart(2, '0')).join('')
}

/** Hue, saturation and lightness of a hex colour, each 0 to 1. */
function hexToHsl(hex: string): [number, number, number] {
  const [rn, gn, bn] = hexToRgb(hex).map(v => v / 255) as [number, number, number]
  const max = Math.max(rn, gn, bn), min = Math.min(rn, gn, bn)
  const l = (max + min) / 2
  let h = 0, s = 0
  if (max !== min) {
    const d = max - min
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min)
    if (max === rn) h = ((gn - bn) / d + (gn < bn ? 6 : 0)) / 6
    else if (max === gn) h = ((bn - rn) / d + 2) / 6
    else h = ((rn - gn) / d + 4) / 6
  }
  return [h, s, l]
}

// --- WCAG contrast math ---

function hexToRgb(hex: string): [number, number, number] {
  hex = hex.replace('#', '')
  if (hex.length === 3) hex = hex[0]! + hex[0]! + hex[1]! + hex[1]! + hex[2]! + hex[2]!
  const n = parseInt(hex, 16)
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255]
}

function relativeLuminance(hex: string): number {
  const linearize = (v: number) => {
    const s = v / 255
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4)
  }
  const [rv, gv, bv] = hexToRgb(hex)
  return 0.2126 * linearize(rv) + 0.7152 * linearize(gv) + 0.0722 * linearize(bv)
}

/** WCAG 2.1 contrast ratio (1 to 21). Order-independent. */
export function contrastRatio(a: string, b: string): number {
  const la = relativeLuminance(a)
  const lb = relativeLuminance(b)
  const [light, dark] = la > lb ? [la, lb] : [lb, la]
  return (light + 0.05) / (dark + 0.05)
}
