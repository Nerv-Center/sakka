// Measures text contrast as the browser draws it: the computed text colour against the colour under it, with
// translucent fills (badge tints are color-mix() with transparent) composited over the first opaque ancestor.
import type { APIRequestContext, Locator } from '@playwright/test'
import { contrastRatio } from '../../src/utils/admin-palette'

export interface AdminTheme {
  mode: 'light' | 'dark'
  contrast: 'normal' | 'high'
}

/** Every admin theme a badge has to read in. */
export const ADMIN_THEMES: readonly AdminTheme[] = [
  { mode: 'light', contrast: 'normal' },
  { mode: 'dark', contrast: 'normal' },
  { mode: 'light', contrast: 'high' },
  { mode: 'dark', contrast: 'high' },
]

/** WCAG text contrast a theme requires: AA in normal contrast, AAA in high contrast. */
export const requiredContrast = (theme: AdminTheme): number => theme.contrast === 'high' ? 7 : 4.5

export const themeName = (theme: AdminTheme): string => `${theme.mode}, ${theme.contrast} contrast`

/** Saves the theme as the signed-in user's preference, which the admin applies on its next load. */
export async function saveAdminTheme(request: APIRequestContext, theme: AdminTheme | null): Promise<void> {
  const data = theme
    ? { 'admin-theme-mode': theme.mode, 'admin-contrast': theme.contrast }
    : { 'admin-theme-mode': 'auto', 'admin-contrast': 'normal' }
  const response = await request.patch('/api/settings/user', { data })
  if (!response.ok()) throw new Error(`saving the admin theme failed: ${response.status()} ${await response.text()}`)
}

export interface DrawnText {
  text: string
  fill: string
  ratio: number
}

/** The element's text colour, the opaque colour under it, and their WCAG contrast ratio. */
export async function drawnText(locator: Locator): Promise<DrawnText> {
  const { text, fill } = await locator.evaluate((element) => {
    const parse = (value: string): [number, number, number, number] => {
      const srgb = /^color\(srgb ([-\d.e]+) ([-\d.e]+) ([-\d.e]+)(?: \/ ([\d.e-]+))?\)$/.exec(value)
      if (srgb) return [Number(srgb[1]) * 255, Number(srgb[2]) * 255, Number(srgb[3]) * 255, srgb[4] === undefined ? 1 : Number(srgb[4])]
      const rgb = /^rgba?\(([\d.]+), ([\d.]+), ([\d.]+)(?:, ([\d.]+))?\)$/.exec(value)
      if (rgb) return [Number(rgb[1]), Number(rgb[2]), Number(rgb[3]), rgb[4] === undefined ? 1 : Number(rgb[4])]
      throw new Error(`unrecognised colour value: ${value}`)
    }
    const layers: [number, number, number, number][] = []
    for (let node: Element | null = element; node; node = node.parentElement) {
      const layer = parse(getComputedStyle(node).backgroundColor)
      if (layer[3] > 0) layers.push(layer)
      if (layer[3] >= 1) break
    }
    if (layers.length === 0 || layers[layers.length - 1]![3] < 1) throw new Error('no opaque background under the element')
    let under: [number, number, number] = [0, 0, 0]
    for (const [r, g, b, a] of layers.reverse()) under = [r * a + under[0] * (1 - a), g * a + under[1] * (1 - a), b * a + under[2] * (1 - a)]
    const hex = (channels: number[]) => '#' + channels.map(v => Math.round(Math.min(255, Math.max(0, v))).toString(16).padStart(2, '0')).join('')
    const [r, g, b] = parse(getComputedStyle(element).color)
    return { text: hex([r, g, b]), fill: hex(under) }
  })
  return { text, fill, ratio: contrastRatio(text, fill) }
}
