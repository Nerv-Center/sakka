import { describe, it, expect } from 'vitest'
import {
  classifyValue,
  parseCssVars,
  replaceVarInBlock,
  varLabel,
  editableVarGroups,
  VAR_GROUPS,
  colorToHex,
  parseRangeValue,
  formatRangeValue,
  RANGE_META,
  ensureRequiredVars,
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

describe('VAR_GROUPS', () => {
  it('names the content column group Content', () => {
    expect(VAR_GROUPS.find(g => g.key === 'body')?.label).toBe('Content')
  })
})

// Token themes save token overrides only. The Body, Header and Footer panels
// edit stylesheet variables that aren't tokens (content-bg, content-radius,
// nav-bg, footer-bg), so in a token theme their edits changed the preview and
// were then lost.
describe('editableVarGroups', () => {
  const keys = (tokenMode: boolean) => editableVarGroups(VAR_GROUPS, tokenMode).map(g => g.key)

  it('leaves out the panels a token theme cannot save', () => {
    expect(keys(true)).not.toContain('body')
    expect(keys(true)).not.toContain('header')
    expect(keys(true)).not.toContain('footer')
    expect(keys(true)).toEqual(['colors', 'typography', 'background', 'decoration'])
  })

  it('keeps every panel for a theme edited as a stylesheet', () => {
    expect(keys(false)).toEqual(VAR_GROUPS.map(g => g.key))
  })
})

describe('varLabel', () => {
  it('returns a known label for mapped names', () => {
    expect(varLabel('bg')).toBe('Background')
    expect(varLabel('fg')).toBe('Foreground')
    expect(varLabel('accent')).toBe('Accent')
    expect(varLabel('font-family')).toBe('Font')
    expect(varLabel('deco-opacity')).toBe('Decoration opacity')
    expect(varLabel('muted')).toBe('Muted text')
    expect(varLabel('nav-bg')).toBe('Header background')
  })

  it('auto-generates a sentence-case label for unknown names', () => {
    expect(varLabel('custom-var')).toBe('Custom var')
    expect(varLabel('header-height')).toBe('Header height')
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
  const meta = RANGE_META['deco-x']!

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
    expect(formatRangeValue(50, RANGE_META['deco-x']!)).toBe('50%')
    expect(formatRangeValue(100, RANGE_META['deco-width']!)).toBe('100px')
    expect(formatRangeValue(90, RANGE_META['deco-rotate']!)).toBe('90deg')
  })

  it('omits unit when unit is empty', () => {
    expect(formatRangeValue(0.5, RANGE_META['deco-scale']!)).toBe('0.5')
    expect(formatRangeValue(1, RANGE_META['deco-opacity']!)).toBe('1')
  })
})

describe('ensureRequiredVars', () => {
  it('injects missing vars into :root', () => {
    const css = ':root {\n    --bg: #fafafa;\n    --bg-image: none;\n}'
    const result = ensureRequiredVars(css)
    // bg-image exists so it shouldn't be duplicated
    expect(result.match(/--bg-image/g)).toHaveLength(1)
    // bg-size should be injected
    expect(result).toContain('--bg-size: cover;')
    expect(result).toContain('--bg-position: center center;')
    expect(result).toContain('--bg-repeat: no-repeat;')
    expect(result).toContain('--bg-attachment: scroll;')
    expect(result).toContain('--bg-opacity: 1;')
    expect(result).toContain('--bg-blend: normal;')
  })

  it('does nothing when all vars already exist', () => {
    const css = `:root {
    --bg: #fafafa;
    --bg-image: none;
    --bg-size: cover;
    --bg-position: center center;
    --bg-repeat: no-repeat;
    --bg-attachment: scroll;
    --bg-opacity: 1;
    --bg-blend: normal;
    --bg-film: none;
    --bg-crush: 0;
    --deco-image: none;
    --deco-x: 50%;
    --deco-y: 50%;
    --deco-width: 300px;
    --deco-scale: 1;
    --deco-rotate: 0deg;
    --deco-opacity: 1;
}`
    const result = ensureRequiredVars(css)
    expect(result).toBe(css)
  })

  it('preserves existing content outside :root', () => {
    const css = ':root {\n    --bg: #fff;\n}\nbody { color: red; }'
    const result = ensureRequiredVars(css)
    expect(result).toContain('body { color: red; }')
    expect(result).toContain('--bg-size: cover;')
  })

  it('returns unchanged CSS when no :root block', () => {
    const css = 'body { color: red; }'
    const result = ensureRequiredVars(css)
    expect(result).toBe(css)
  })

  it('injected vars are parseable and replaceable', () => {
    const css = ':root {\n    --bg: #fafafa;\n    --bg-image: none;\n}'
    const migrated = ensureRequiredVars(css)

    // Parse should find the injected vars
    const vars = parseCssVars(migrated, 'light')
    const bgSize = vars.find(v => v.name === 'bg-size')
    expect(bgSize).toBeDefined()
    expect(bgSize!.value).toBe('cover')

    const bgRepeat = vars.find(v => v.name === 'bg-repeat')
    expect(bgRepeat).toBeDefined()
    expect(bgRepeat!.value).toBe('no-repeat')

    // Replace should work on injected vars
    const updated = replaceVarInBlock(migrated, /:root\s*\{[^}]+\}/, 'bg-size', 'contain')
    const vars2 = parseCssVars(updated, 'light')
    expect(vars2.find(v => v.name === 'bg-size')!.value).toBe('contain')
  })
})

// ── Regression tests ────────────────────────────────────────────────

describe('colorToHex regression', () => {
  // Regression: fix(web) resolve var() references in theme editor color picker
  it('passes through var() references unchanged (not a hex color)', () => {
    expect(colorToHex('var(--bg)')).toBe('var(--bg)')
  })

  it('converts 3-digit hex to 6-digit', () => {
    expect(colorToHex('#abc')).toBe('#aabbcc')
    expect(colorToHex('#fff')).toBe('#ffffff')
  })

  it('passes through valid 6-digit hex unchanged', () => {
    expect(colorToHex('#1a2b3c')).toBe('#1a2b3c')
  })

  it('passes through rgb() values unchanged', () => {
    expect(colorToHex('rgb(255, 0, 0)')).toBe('rgb(255, 0, 0)')
  })

  it('handles empty string', () => {
    expect(colorToHex('')).toBe('')
  })
})

describe('classifyValue regression — var() is treated as text', () => {
  // Regression: var(--bg) was misclassified, causing color picker to render
  // for CSS variable references
  it('classifies var() as text, not color', () => {
    expect(classifyValue('var(--bg)')).toBe('text')
    expect(classifyValue('var(--fg, #fff)')).toBe('text')
  })
})
