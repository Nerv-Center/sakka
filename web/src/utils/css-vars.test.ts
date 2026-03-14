import { describe, it, expect } from 'vitest'
import {
  classifyValue,
  parseCssVars,
  replaceVarInBlock,
  varLabel,
  colorToHex,
  parseRangeValue,
  formatRangeValue,
  RANGE_META,
} from './css-vars'

describe('classifyValue', () => {
  describe('color detection', () => {
    it('recognizes 3-digit hex', () => {
      expect(classifyValue('#fff')).toBe('color')
      expect(classifyValue('#ABC')).toBe('color')
    })

    it('recognizes 6-digit hex', () => {
      expect(classifyValue('#ff00aa')).toBe('color')
      expect(classifyValue('#AABBCC')).toBe('color')
    })

    it('recognizes 8-digit hex (with alpha)', () => {
      expect(classifyValue('#ff00aa80')).toBe('color')
    })

    it('recognizes rgb()', () => {
      expect(classifyValue('rgb(255, 0, 0)')).toBe('color')
      expect(classifyValue('RGB(0,0,0)')).toBe('color')
    })

    it('recognizes rgba()', () => {
      expect(classifyValue('rgba(255, 0, 0, 0.5)')).toBe('color')
    })

    it('recognizes hsl()', () => {
      expect(classifyValue('hsl(120, 50%, 50%)')).toBe('color')
    })

    it('recognizes hsla()', () => {
      expect(classifyValue('hsla(120, 50%, 50%, 0.5)')).toBe('color')
    })
  })

  describe('size detection', () => {
    it('recognizes px values', () => {
      expect(classifyValue('16px')).toBe('size')
    })

    it('recognizes rem values', () => {
      expect(classifyValue('1.5rem')).toBe('size')
    })

    it('recognizes em values', () => {
      expect(classifyValue('2em')).toBe('size')
    })

    it('recognizes percentage values', () => {
      expect(classifyValue('50%')).toBe('size')
    })

    it('recognizes decimal sizes', () => {
      expect(classifyValue('0.875rem')).toBe('size')
    })
  })

  describe('image detection', () => {
    it('recognizes url()', () => {
      expect(classifyValue('url(/images/bg.png)')).toBe('image')
      expect(classifyValue('URL("https://example.com/bg.jpg")')).toBe('image')
    })

    it('recognizes none', () => {
      expect(classifyValue('none')).toBe('image')
    })
  })

  describe('text fallback', () => {
    it('falls back to text for font families', () => {
      expect(classifyValue('"Inter", sans-serif')).toBe('text')
    })

    it('falls back to text for var() references', () => {
      expect(classifyValue('var(--bg)')).toBe('text')
    })

    it('falls back to text for bare strings', () => {
      expect(classifyValue('bold')).toBe('text')
    })

    it('falls back to text for empty string', () => {
      expect(classifyValue('')).toBe('text')
    })
  })
})

describe('parseCssVars', () => {
  const sampleCSS = `
:root {
  --bg: #ffffff;
  --fg: #1a1a1a;
  --accent: hsl(220, 60%, 50%);
  --font-family: "Inter", sans-serif;
  --deco-x: 50%;
  --nav-bg: var(--bg);
}

[data-theme="dark"] {
  --bg: #0a0a0a;
  --fg: #e8e8e8;
}
`

  it('parses light mode variables from :root block', () => {
    const vars = parseCssVars(sampleCSS, 'light')
    expect(vars).toHaveLength(6)
    expect(vars[0]).toEqual({ name: 'bg', value: '#ffffff', kind: 'color' })
  })

  it('parses dark mode variables', () => {
    const vars = parseCssVars(sampleCSS, 'dark')
    expect(vars).toHaveLength(2)
    expect(vars[0]).toEqual({ name: 'bg', value: '#0a0a0a', kind: 'color' })
  })

  it('applies KIND_OVERRIDES for known names', () => {
    const vars = parseCssVars(sampleCSS, 'light')
    const fontFamily = vars.find(v => v.name === 'font-family')
    expect(fontFamily?.kind).toBe('font')
    const navBg = vars.find(v => v.name === 'nav-bg')
    expect(navBg?.kind).toBe('color')
  })

  it('applies range kind for RANGE_META keys', () => {
    const vars = parseCssVars(sampleCSS, 'light')
    const decoX = vars.find(v => v.name === 'deco-x')
    expect(decoX?.kind).toBe('range')
  })

  it('defaults to light mode when mode is omitted', () => {
    const vars = parseCssVars(sampleCSS)
    expect(vars).toHaveLength(6)
  })

  it('returns empty array when no matching block is found', () => {
    expect(parseCssVars('body { color: red; }', 'light')).toEqual([])
    expect(parseCssVars('', 'dark')).toEqual([])
  })
})

describe('replaceVarInBlock', () => {
  it('replaces a variable value within the matched block', () => {
    const css = ':root { --bg: #fff; --fg: #000; }'
    const result = replaceVarInBlock(css, /:root\s*\{[^}]+\}/, 'bg', '#aaa')
    expect(result).toContain('--bg: #aaa;')
    expect(result).toContain('--fg: #000;')
  })

  it('leaves the string unchanged if variable is not found', () => {
    const css = ':root { --bg: #fff; }'
    const result = replaceVarInBlock(css, /:root\s*\{[^}]+\}/, 'nonexistent', '#aaa')
    expect(result).toBe(css)
  })

  it('leaves other blocks untouched', () => {
    const css = ':root { --bg: #fff; } [data-theme="dark"] { --bg: #000; }'
    const result = replaceVarInBlock(css, /:root\s*\{[^}]+\}/, 'bg', '#aaa')
    expect(result).toContain('--bg: #aaa;')
    // The dark block should still have #000
    expect(result).toContain('[data-theme="dark"] { --bg: #000; }')
  })
})

describe('varLabel', () => {
  it('returns a known label for mapped names', () => {
    expect(varLabel('bg')).toBe('Background')
    expect(varLabel('fg')).toBe('Foreground')
    expect(varLabel('accent')).toBe('Accent')
    expect(varLabel('font-family')).toBe('Font')
    expect(varLabel('deco-opacity')).toBe('Decoration Opacity')
  })

  it('auto-generates a title-cased label for unknown names', () => {
    expect(varLabel('custom-var')).toBe('Custom Var')
    expect(varLabel('header-height')).toBe('Header Height')
  })

  it('handles single-word names', () => {
    expect(varLabel('width')).toBe('Width')
  })
})

describe('colorToHex', () => {
  it('returns 6-digit hex unchanged', () => {
    expect(colorToHex('#aabbcc')).toBe('#aabbcc')
    expect(colorToHex('#AABBCC')).toBe('#AABBCC')
  })

  it('expands 3-digit hex to 6-digit', () => {
    expect(colorToHex('#abc')).toBe('#aabbcc')
    expect(colorToHex('#fff')).toBe('#ffffff')
    expect(colorToHex('#000')).toBe('#000000')
  })

  it('returns non-hex values unchanged', () => {
    expect(colorToHex('rgb(255,0,0)')).toBe('rgb(255,0,0)')
    expect(colorToHex('var(--bg)')).toBe('var(--bg)')
  })
})

describe('parseRangeValue', () => {
  const meta = RANGE_META['deco-x']

  it('parses numeric value from string with unit', () => {
    expect(parseRangeValue('50%', meta)).toBe(50)
    expect(parseRangeValue('100px', meta)).toBe(100)
  })

  it('parses plain number strings', () => {
    expect(parseRangeValue('42', meta)).toBe(42)
  })

  it('parses decimal values', () => {
    expect(parseRangeValue('0.5', meta)).toBe(0.5)
  })

  it('returns meta.min for non-numeric strings', () => {
    expect(parseRangeValue('abc', meta)).toBe(meta.min)
    expect(parseRangeValue('', meta)).toBe(meta.min)
  })
})

describe('formatRangeValue', () => {
  it('appends unit when unit is non-empty', () => {
    expect(formatRangeValue(50, RANGE_META['deco-x'])).toBe('50%')
    expect(formatRangeValue(100, RANGE_META['deco-width'])).toBe('100px')
    expect(formatRangeValue(90, RANGE_META['deco-rotate'])).toBe('90deg')
  })

  it('omits unit when unit is empty', () => {
    expect(formatRangeValue(0.5, RANGE_META['deco-scale'])).toBe('0.5')
    expect(formatRangeValue(1, RANGE_META['deco-opacity'])).toBe('1')
  })
})
