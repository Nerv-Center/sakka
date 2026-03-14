import { describe, it, expect } from 'vitest'
import { hexToHsl, generatePalette, applySeedToCSS } from './seed-palette'

describe('hexToHsl', () => {
  it('converts pure red', () => {
    const [h, s, l] = hexToHsl('#ff0000')
    expect(h).toBe(0)
    expect(s).toBe(100)
    expect(l).toBeCloseTo(50, 0)
  })

  it('converts pure green', () => {
    const [h, s, l] = hexToHsl('#00ff00')
    expect(h).toBe(120)
    expect(s).toBe(100)
    expect(l).toBeCloseTo(50, 0)
  })

  it('converts pure blue', () => {
    const [h, s, l] = hexToHsl('#0000ff')
    expect(h).toBe(240)
    expect(s).toBe(100)
    expect(l).toBeCloseTo(50, 0)
  })

  it('converts white', () => {
    const [h, s, l] = hexToHsl('#ffffff')
    expect(s).toBe(0)
    expect(l).toBe(100)
  })

  it('converts black', () => {
    const [h, s, l] = hexToHsl('#000000')
    expect(s).toBe(0)
    expect(l).toBe(0)
  })

  it('converts mid-gray', () => {
    const [h, s, l] = hexToHsl('#808080')
    expect(s).toBe(0)
    expect(l).toBeCloseTo(50, 0)
  })

  it('handles 3-digit hex', () => {
    const [h, s, l] = hexToHsl('#f00')
    expect(h).toBe(0)
    expect(s).toBe(100)
    expect(l).toBeCloseTo(50, 0)
  })

  it('handles hex without hash', () => {
    const [h, s, l] = hexToHsl('ff0000')
    expect(h).toBe(0)
    expect(s).toBe(100)
  })
})

describe('generatePalette', () => {
  it('returns light and dark objects with expected keys', () => {
    const palette = generatePalette('#3366cc')
    const expectedKeys = ['bg', 'fg', 'accent', 'muted', 'border', 'card-bg', 'code-bg', 'code-border']

    expect(Object.keys(palette.light).sort()).toEqual(expectedKeys.sort())
    expect(Object.keys(palette.dark).sort()).toEqual(expectedKeys.sort())
  })

  it('produces valid hex color values', () => {
    const palette = generatePalette('#3366cc')
    const hexRegex = /^#[0-9a-f]{6}$/

    for (const value of Object.values(palette.light)) {
      expect(value).toMatch(hexRegex)
    }
    for (const value of Object.values(palette.dark)) {
      expect(value).toMatch(hexRegex)
    }
  })

  it('light bg is lighter than dark bg', () => {
    const palette = generatePalette('#3366cc')
    const lightBgLightness = hexToHsl(palette.light.bg)[2]
    const darkBgLightness = hexToHsl(palette.dark.bg)[2]
    expect(lightBgLightness).toBeGreaterThan(darkBgLightness)
  })

  it('light fg is darker than dark fg', () => {
    const palette = generatePalette('#3366cc')
    const lightFgLightness = hexToHsl(palette.light.fg)[2]
    const darkFgLightness = hexToHsl(palette.dark.fg)[2]
    expect(lightFgLightness).toBeLessThan(darkFgLightness)
  })

  it('preserves the seed hue in accent colors', () => {
    const seedHue = hexToHsl('#3366cc')[0]
    const palette = generatePalette('#3366cc')
    const lightAccentHue = hexToHsl(palette.light.accent)[0]
    const darkAccentHue = hexToHsl(palette.dark.accent)[0]

    // Hues should be within a few degrees (rounding)
    expect(Math.abs(lightAccentHue - seedHue)).toBeLessThan(3)
    expect(Math.abs(darkAccentHue - seedHue)).toBeLessThan(3)
  })

  it('produces a mostly desaturated palette from a gray seed', () => {
    const palette = generatePalette('#808080')
    // Gray seed (s=0) should produce desaturated surfaces
    const bgSat = hexToHsl(palette.light.bg)[1]
    expect(bgSat).toBeLessThan(1)
  })
})

describe('applySeedToCSS', () => {
  const templateCSS = `
:root {
  --bg: #ffffff;
  --fg: #1a1a1a;
  --accent: #3366cc;
  --muted: #666666;
  --border: #e0e0e0;
  --card-bg: #ffffff;
  --code-bg: #f5f5f5;
  --code-border: #e0e0e0;
  --font-family: "Inter", sans-serif;
}

[data-theme="dark"] {
  --bg: #0a0a0a;
  --fg: #e8e8e8;
  --accent: #6699ff;
  --muted: #888888;
  --border: #2a2a2a;
  --card-bg: #141414;
  --code-bg: #111111;
  --code-border: #333333;
}
`

  it('replaces color variables in both light and dark blocks', () => {
    const result = applySeedToCSS(templateCSS, '#cc3366')
    const palette = generatePalette('#cc3366')

    // Check that the light bg was replaced
    expect(result).toContain(`--bg: ${palette.light.bg};`)
    // Check that the dark bg was replaced
    expect(result).toContain(`--bg: ${palette.dark.bg};`)
  })

  it('preserves non-color variables like font-family', () => {
    const result = applySeedToCSS(templateCSS, '#cc3366')
    expect(result).toContain('--font-family: "Inter", sans-serif;')
  })

  it('does not corrupt CSS structure', () => {
    const result = applySeedToCSS(templateCSS, '#cc3366')
    // Both blocks should still exist
    expect(result).toContain(':root {')
    expect(result).toContain('[data-theme="dark"] {')
  })
})
