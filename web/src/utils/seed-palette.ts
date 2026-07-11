// Seed palette — generate a full theme color scheme from a single color.
// Inspired by Flutter's ColorScheme.fromSeed(): pick one color, get a
// harmonious light + dark palette with proper contrast.

function clamp(v: number, min: number, max: number): number {
  return Math.min(Math.max(v, min), max)
}

function hexToRgb(hex: string): [number, number, number] {
  hex = hex.replace('#', '')
  if (hex.length === 3) hex = hex[0]! + hex[0]! + hex[1]! + hex[1]! + hex[2]! + hex[2]!
  const n = parseInt(hex, 16)
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255]
}

function rgbToHex(r: number, g: number, b: number): string {
  return '#' + [r, g, b]
    .map(v => Math.round(clamp(v, 0, 255)).toString(16).padStart(2, '0'))
    .join('')
}

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  r /= 255; g /= 255; b /= 255
  const max = Math.max(r, g, b), min = Math.min(r, g, b)
  const l = (max + min) / 2
  if (max === min) return [0, 0, l * 100]
  const d = max - min
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min)
  let h: number
  if (max === r) h = ((g - b) / d + (g < b ? 6 : 0)) / 6
  else if (max === g) h = ((b - r) / d + 2) / 6
  else h = ((r - g) / d + 4) / 6
  return [h * 360, s * 100, l * 100]
}

function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  h /= 360; s /= 100; l /= 100
  if (s === 0) {
    const v = Math.round(l * 255)
    return [v, v, v]
  }
  const hue2rgb = (p: number, q: number, t: number) => {
    if (t < 0) t += 1
    if (t > 1) t -= 1
    if (t < 1 / 6) return p + (q - p) * 6 * t
    if (t < 1 / 2) return q
    if (t < 2 / 3) return p + (q - p) * (2 / 3 - t) * 6
    return p
  }
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s
  const p = 2 * l - q
  return [
    Math.round(hue2rgb(p, q, h + 1 / 3) * 255),
    Math.round(hue2rgb(p, q, h) * 255),
    Math.round(hue2rgb(p, q, h - 1 / 3) * 255),
  ]
}

function hslHex(h: number, s: number, l: number): string {
  return rgbToHex(...hslToRgb(h, clamp(s, 0, 100), clamp(l, 0, 100)))
}

export function hexToHsl(hex: string): [number, number, number] {
  return rgbToHsl(...hexToRgb(hex))
}

export interface SeedPalette {
  light: Record<string, string>
  dark: Record<string, string>
}

/**
 * Generate a full light + dark color palette from a single seed hex color.
 * The seed becomes the accent; all other colors derive from its hue.
 */
export function generatePalette(seedHex: string): SeedPalette {
  const [h, s, l] = hexToHsl(seedHex)

  // Scale saturation for neutral surfaces — vivid seeds get tinted neutrals,
  // desaturated seeds stay monochrome.
  const surfS = s * 0.08
  const uiS = s * 0.12

  return {
    light: {
      'bg':          hslHex(h, surfS, 97),
      'fg':          hslHex(h, uiS, 13),
      'accent':      hslHex(h, s, clamp(l, 35, 55)),
      'muted':       hslHex(h, uiS * 1.3, 40),
      'border':      hslHex(h, surfS, 90),
      'card-bg':     hslHex(h, surfS * 0.5, 100),
      'code-bg':     hslHex(h, surfS, 96),
      'code-border': hslHex(h, surfS, 89),
    },
    dark: {
      'bg':          hslHex(h, surfS, 8),
      'fg':          hslHex(h, surfS * 0.5, 91),
      'accent':      hslHex(h, s * 0.9, clamp(l + 15, 55, 75)),
      'muted':       hslHex(h, uiS * 0.8, 53),
      'border':      hslHex(h, surfS, 18),
      'card-bg':     hslHex(h, surfS, 12),
      'code-bg':     hslHex(h, surfS, 10),
      'code-border': hslHex(h, surfS, 20),
    },
  }
}

/**
 * Apply a seed palette to a theme's style.css content.
 * Replaces color variables in :root (light), [data-theme="dark"],
 * and @media prefers-color-scheme dark blocks.
 */
export function applySeedToCSS(css: string, seedHex: string): string {
  const { light, dark } = generatePalette(seedHex)

  // :root block — light mode
  css = replaceVarsInBlock(css, /:root\s*\{[^}]+\}/, light)

  // [data-theme="dark"] block — explicit dark mode
  css = replaceVarsInBlock(css, /\[data-theme="dark"\]\s*\{[^}]+\}/, dark)

  // @media prefers-color-scheme: dark — auto dark mode (nested block)
  css = replaceVarsInBlock(css, /:root:not\(\[data-theme="light"\]\)\s*\{[^}]+\}/, dark)

  return css
}

function replaceVarsInBlock(
  css: string,
  blockRegex: RegExp,
  vars: Record<string, string>,
): string {
  return css.replace(blockRegex, (block) => {
    let result = block
    for (const [name, value] of Object.entries(vars)) {
      result = result.replace(
        new RegExp(`(--${name}\\s*:\\s*)[^;]+(;)`),
        `$1${value}$2`,
      )
    }
    return result
  })
}
