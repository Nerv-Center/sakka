import { describe, it, expect } from 'vitest'
import { readFile } from 'node:fs/promises'
import {
  parseForbidden,
  scanFileText,
  scanAccentUtilities,
  scanGrayUtilities,
  isNeutralGrayHex,
  scanStyleGrayHexes,
  scanStyleAccentHexes,
  collectViolations,
  TOKENS_FILE,
  scanSkinFile,
} from './check-theme-tokens.mjs'

const SAMPLE_CSS = `
@layer admin-tokens {
:root {
  --admin-bg: #fbfaf6;
  --admin-surface: #ffffff;
  --admin-fg: #1a1813;
  --admin-border: #ece8db;
  --admin-accent: #1e3d6f;
  --admin-danger: #a04848;
  --admin-rail-bg: #0d2240;
}
[data-admin-theme="dark"] {
  --admin-bg: #11111b;
  --admin-surface: #1e1e2e;
  --admin-fg: #cdd6f4;
  --admin-border: #2a2a3e;
  --admin-accent: #89b4fa;
}
}
`

describe('parseForbidden', () => {
  const forbidden = parseForbidden(SAMPLE_CSS)

  it('flags the light values of mode-varying tokens', () => {
    expect(forbidden.get('#fbfaf6')).toEqual(['--admin-bg'])
    expect(forbidden.get('#1a1813')).toEqual(['--admin-fg'])
    expect(forbidden.get('#ece8db')).toEqual(['--admin-border'])
    expect(forbidden.get('#1e3d6f')).toEqual(['--admin-accent'])
  })

  it('excludes generic white/black even when the token is mode-varying', () => {
    // --admin-surface is #ffffff (light) / #1e1e2e (dark): varying but generic.
    expect(forbidden.has('#ffffff')).toBe(false)
  })

  it('excludes mode-independent constants (no differing dark override)', () => {
    // --admin-danger and --admin-rail-bg have no dark override at all.
    expect(forbidden.has('#a04848')).toBe(false)
    expect(forbidden.has('#0d2240')).toBe(false)
  })
})

describe('scanFileText', () => {
  const forbidden = parseForbidden(SAMPLE_CSS)

  it('flags an inlined light token value inside a <style> block', () => {
    const vue = `<template><div/></template>\n<style scoped>\n.x { color: #1a1813; }\n</style>\n`
    const v = scanFileText(vue, forbidden, 'X.vue')
    expect(v).toHaveLength(1)
    expect(v[0]).toMatchObject({ hex: '#1a1813', tokens: ['--admin-fg'], line: 3 })
  })

  it('ignores forbidden hex outside a <style> block (template/script)', () => {
    const vue =
      `<template><div style="color:#1a1813"/></template>\n` +
      `<script>const c = '#ece8db'</script>\n`
    expect(scanFileText(vue, forbidden, 'X.vue')).toHaveLength(0)
  })

  it('allows var(--token, #hex) fallbacks', () => {
    const vue = `<style>\n.x { color: var(--admin-accent, #1e3d6f); }\n</style>\n`
    expect(scanFileText(vue, forbidden, 'X.vue')).toHaveLength(0)
  })

  it('honours the trailing theme-token-allow opt-out', () => {
    const vue = `<style>\n.x { color: #1a1813; /* theme-token-allow: fixed */ }\n</style>\n`
    expect(scanFileText(vue, forbidden, 'X.vue')).toHaveLength(0)
  })

  it('passes chrome that correctly uses the tokens', () => {
    const vue = `<style>\n.x { color: var(--admin-fg); background: var(--admin-surface); }\n</style>\n`
    expect(scanFileText(vue, forbidden, 'X.vue')).toHaveLength(0)
  })

  it('matches the literal case-insensitively', () => {
    const vue = `<style>\n.x { color: #1A1813; }\n</style>\n`
    expect(scanFileText(vue, forbidden, 'X.vue')).toHaveLength(1)
  })
})

describe('scanAccentUtilities', () => {
  it('flags a raw indigo/blue/sky accent utility class', () => {
    const v = scanAccentUtilities(`<template><a class="text-indigo-600">x</a></template>\n`, 'X.vue')
    expect(v).toHaveLength(1)
    expect(v[0]).toMatchObject({ kind: 'accent-utility', line: 1, matches: ['indigo-600'] })
  })

  it('reports every distinct shade on the line, once', () => {
    const v = scanAccentUtilities(`<div class="bg-blue-50 text-blue-600 border-b-sky-500" />\n`, 'X.vue')
    expect(v).toHaveLength(1)
    expect(v[0].matches).toEqual(['blue-50', 'blue-600', 'sky-500'])
  })

  it('does NOT flag the admin-accent tokens or unrelated colours', () => {
    const ok = `<a class="text-admin-accent bg-admin-accent-soft border-admin-accent" />\n` +
      `<span class="bg-amber-50 text-emerald-700 text-red-500" />\n`
    expect(scanAccentUtilities(ok, 'X.vue')).toHaveLength(0)
  })

  it('honours theme-token-allow on the same line', () => {
    const vue = `<div class="bg-indigo-50 text-indigo-700" /> <!-- theme-token-allow: badge -->\n`
    expect(scanAccentUtilities(vue, 'X.vue')).toHaveLength(0)
  })

  it('honours theme-token-allow on the line directly above', () => {
    const vue = `<!-- theme-token-allow: selection wash -->\n<div class="bg-indigo-500/20" />\n`
    expect(scanAccentUtilities(vue, 'X.vue')).toHaveLength(0)
  })

  it('honours the per-file theme-palette-file marker', () => {
    const vue = `<script>// theme-palette-file: named palette\nconst m = { a: 'bg-indigo-50 text-indigo-700', b: 'text-blue-600' }</script>\n`
    expect(scanAccentUtilities(vue, 'X.vue')).toHaveLength(0)
  })

  it('does not match colour words in prose (needs a utility prefix)', () => {
    expect(scanAccentUtilities(`<!-- the indigo 600 theme -->\n`, 'X.vue')).toHaveLength(0)
  })
})

describe('scanGrayUtilities', () => {
  it('flags a raw gray utility class', () => {
    const v = scanGrayUtilities(`<template><p class="text-gray-600">x</p></template>\n`, 'X.vue')
    expect(v).toHaveLength(1)
    expect(v[0]).toMatchObject({ kind: 'gray-utility', line: 1, matches: ['gray-600'] })
  })

  it('flags solid bg-white but NOT translucent bg-white/30', () => {
    expect(scanGrayUtilities(`<div class="bg-white" />\n`, 'X.vue')).toHaveLength(1)
    expect(scanGrayUtilities(`<div class="bg-white/30" />\n`, 'X.vue')).toHaveLength(0)
  })

  it('reports every distinct gray shade + solid bg-white on the line, once', () => {
    const v = scanGrayUtilities(`<div class="bg-white border-gray-200 text-gray-600 bg-gray-200" />\n`, 'X.vue')
    expect(v).toHaveLength(1)
    expect(v[0].matches).toEqual(['gray-200', 'gray-600', 'bg-white'])
  })

  it('does NOT flag admin tokens, text-white, or non-gray colours', () => {
    const ok = `<div class="bg-admin-surface text-admin-muted border-admin-border text-white bg-amber-50" />\n`
    expect(scanGrayUtilities(ok, 'X.vue')).toHaveLength(0)
  })

  it('skips <style> blocks (targets utility classes, not raw CSS)', () => {
    const vue = `<style>\n.x { color: #6b7280; background: white; }\n</style>\n`
    expect(scanGrayUtilities(vue, 'X.vue')).toHaveLength(0)
  })

  it('honours theme-token-allow on the same line and the line above', () => {
    expect(scanGrayUtilities(`<div class="bg-gray-50" /> <!-- theme-token-allow: preview -->\n`, 'X.vue')).toHaveLength(0)
    expect(scanGrayUtilities(`<!-- theme-token-allow: preview -->\n<div class="bg-gray-50" />\n`, 'X.vue')).toHaveLength(0)
  })

  it('honours the per-file theme-palette-file marker', () => {
    const vue = `<script>// theme-palette-file: light room\nconst c = 'bg-white text-gray-900'</script>\n`
    expect(scanGrayUtilities(vue, 'X.vue')).toHaveLength(0)
  })

  it('does not match colour words in prose (needs a utility prefix)', () => {
    expect(scanGrayUtilities(`<!-- a gray 600 surface -->\n`, 'X.vue')).toHaveLength(0)
  })
})

describe('isNeutralGrayHex', () => {
  it('flags exact Tailwind neutral-ramp values (any ramp)', () => {
    // gray-500, gray-200, gray-700, slate-700, zinc-700, neutral-700, stone-700
    for (const h of ['#6b7280', '#e5e7eb', '#374151', '#334155', '#3f3f46', '#404040', '#44403c']) {
      expect(isNeutralGrayHex(h), h).toBe(true)
    }
  })

  it('flags off-ramp near-pure grays (low channel spread), incl. 3-digit', () => {
    for (const h of ['#1a1a1a', '#888', '#222', '#eee', '#fafbfc']) {
      expect(isNeutralGrayHex(h), h).toBe(true)
    }
  })

  it('does NOT flag pure white/black (handled by GENERIC policy)', () => {
    for (const h of ['#fff', '#ffffff', '#000', '#000000']) {
      expect(isNeutralGrayHex(h), h).toBe(false)
    }
  })

  it('does NOT flag saturated brand/status colours', () => {
    for (const h of ['#1e3d6f', '#a04848', '#4338ca', '#6366f1']) {
      expect(isNeutralGrayHex(h), h).toBe(false)
    }
  })

  it('does NOT flag faint tints (danger pink, accent lilac) — not neutral', () => {
    for (const h of ['#fef2f2', '#faf5ff', '#f5f3ff']) {
      expect(isNeutralGrayHex(h), h).toBe(false)
    }
  })
})

describe('scanStyleGrayHexes', () => {
  it('flags a raw gray hex inside a <style> block', () => {
    const vue = `<style scoped>\n.x { color: #6b7280; }\n</style>\n`
    const v = scanStyleGrayHexes(vue, 'X.vue')
    expect(v).toHaveLength(1)
    expect(v[0]).toMatchObject({ kind: 'gray-style-hex', line: 2, matches: ['#6b7280'] })
  })

  it('flags a SOLID white background but NOT white as text colour', () => {
    expect(scanStyleGrayHexes(`<style>\n.x { background: #fff; }\n</style>\n`, 'X.vue')).toHaveLength(1)
    expect(scanStyleGrayHexes(`<style>\n.x { color: #fff; }\n</style>\n`, 'X.vue')).toHaveLength(0)
  })

  it('ignores gray hex OUTSIDE a <style> block (template/script)', () => {
    const vue = `<template><div style="color:#6b7280"/></template>\n<script>const c='#e5e7eb'</script>\n`
    expect(scanStyleGrayHexes(vue, 'X.vue')).toHaveLength(0)
  })

  it('allows var(--token, #hex) gray fallbacks', () => {
    const vue = `<style>\n.x { color: var(--admin-muted, #6b7280); }\n</style>\n`
    expect(scanStyleGrayHexes(vue, 'X.vue')).toHaveLength(0)
  })

  it('does NOT flag saturated colours or faint tints in <style>', () => {
    const vue = `<style>\n.x { color: #1e3d6f; background: #fef2f2; border-color: #a04848; }\n</style>\n`
    expect(scanStyleGrayHexes(vue, 'X.vue')).toHaveLength(0)
  })

  it('reports each distinct match once, incl. the white background', () => {
    const vue = `<style>\n.x { background: #fff; color: #6b7280; border: 1px solid #e5e7eb; }\n</style>\n`
    const v = scanStyleGrayHexes(vue, 'X.vue')
    expect(v).toHaveLength(1)
    expect(v[0].matches).toEqual(['#6b7280', '#e5e7eb', '#fff (background)'])
  })

  it('honours theme-token-allow on the same line and the line above', () => {
    expect(scanStyleGrayHexes(`<style>\n.x { color: #6b7280; /* theme-token-allow: x */ }\n</style>\n`, 'X.vue')).toHaveLength(0)
    expect(scanStyleGrayHexes(`<style>\n/* theme-token-allow: x */\n.x { color: #6b7280; }\n</style>\n`, 'X.vue')).toHaveLength(0)
  })

  it('honours the per-file theme-palette-file marker', () => {
    const vue = `<style>\n/* theme-palette-file: swatches */\n.x { color: #6b7280; background: #fff; }\n</style>\n`
    expect(scanStyleGrayHexes(vue, 'X.vue')).toHaveLength(0)
  })

  // M6: `white` keyword as a background value
  it('flags background: white keyword in a scoped <style> block', () => {
    const vue = `<style scoped>\n.x { background: white; }\n</style>\n`
    const v = scanStyleGrayHexes(vue, 'X.vue')
    expect(v).toHaveLength(1)
    expect(v[0]).toMatchObject({ kind: 'gray-style-hex', line: 2 })
    expect(v[0].matches).toContain('#fff (background)')
  })

  it('flags background-color: white keyword in a scoped <style> block', () => {
    const vue = `<style scoped>\n.x { background-color: white; }\n</style>\n`
    const v = scanStyleGrayHexes(vue, 'X.vue')
    expect(v).toHaveLength(1)
    expect(v[0].matches).toContain('#fff (background)')
  })

  it('does NOT flag background: white when suppressed by theme-token-allow', () => {
    const vue = `<style>\n.x { background: white; /* theme-token-allow: preview */ }\n</style>\n`
    expect(scanStyleGrayHexes(vue, 'X.vue')).toHaveLength(0)
  })

  it('does NOT flag background: white when using a var() fallback', () => {
    const vue = `<style>\n.x { background: var(--admin-surface, white); }\n</style>\n`
    expect(scanStyleGrayHexes(vue, 'X.vue')).toHaveLength(0)
  })
})

describe('scanStyleAccentHexes', () => {
  // M5: raw accent-ramp hexes inside <style> blocks
  it('flags a raw #6366f1 in a scoped <style> block with suggested token', () => {
    const vue = `<style scoped>\n.x { color: #6366f1; }\n</style>\n`
    const v = scanStyleAccentHexes(vue, 'X.vue')
    expect(v).toHaveLength(1)
    expect(v[0]).toMatchObject({ kind: 'accent-style-hex', file: 'X.vue', line: 2 })
    expect(v[0].matches[0]).toMatch(/--admin-accent/)
  })

  it('flags #eef2ff and reports --admin-accent-soft as suggested token', () => {
    const vue = `<style>\n.x { background: #eef2ff; }\n</style>\n`
    const v = scanStyleAccentHexes(vue, 'X.vue')
    expect(v).toHaveLength(1)
    expect(v[0].matches[0]).toMatch(/--admin-accent-soft/)
  })

  it('flags #4338ca and #a5b4fc in the same line', () => {
    const vue = `<style>\n.x { color: #4338ca; border-color: #a5b4fc; }\n</style>\n`
    const v = scanStyleAccentHexes(vue, 'X.vue')
    expect(v).toHaveLength(1)
    expect(v[0].matches).toHaveLength(2)
  })

  it('does NOT flag accent hexes outside a <style> block', () => {
    const vue = `<template><div style="color:#6366f1" /></template>\n<script>const c='#eef2ff'</script>\n`
    expect(scanStyleAccentHexes(vue, 'X.vue')).toHaveLength(0)
  })

  it('allows var(--token, #hex) fallbacks', () => {
    const vue = `<style>\n.x { background: var(--admin-accent-soft, #eef2ff); }\n</style>\n`
    expect(scanStyleAccentHexes(vue, 'X.vue')).toHaveLength(0)
  })

  it('honours theme-token-allow on the same line', () => {
    const vue = `<style>\n.x { color: #6366f1; /* theme-token-allow: gradient stop */ }\n</style>\n`
    expect(scanStyleAccentHexes(vue, 'X.vue')).toHaveLength(0)
  })

  it('honours theme-token-allow on the line directly above', () => {
    const vue = `<style>\n/* theme-token-allow: visualisation indicator */\n.x { color: #6366f1; }\n</style>\n`
    expect(scanStyleAccentHexes(vue, 'X.vue')).toHaveLength(0)
  })

  it('honours the per-file theme-palette-file marker', () => {
    const vue = `<style>\n/* theme-palette-file: palette */\n.x { color: #6366f1; background: #eef2ff; }\n</style>\n`
    expect(scanStyleAccentHexes(vue, 'X.vue')).toHaveLength(0)
  })

  it('does NOT flag unrelated saturated colours (e.g. red, green, orange)', () => {
    const vue = `<style>\n.x { color: #ef4444; background: #22c55e; border-color: #f59e0b; }\n</style>\n`
    expect(scanStyleAccentHexes(vue, 'X.vue')).toHaveLength(0)
  })
})

// Doubles as the CI gate: the real source tree must stay clean across all rules.
describe('repository gate', () => {
  it('derives a non-empty forbidden set from the real tokens file', async () => {
    const forbidden = parseForbidden(await readFile(TOKENS_FILE, 'utf8'))
    expect(forbidden.size).toBeGreaterThan(0)
  })

  it('no component hardcodes theme-ignoring colour (inlined token / raw accent / raw gray)', async () => {
    const { violations } = await collectViolations()
    const detail = violations
      .map((v) => v.kind === 'inlined-token'
        ? `  ${v.file}:${v.line}  ${v.hex} -> ${v.tokens.map((t) => `var(${t})`).join('/')}`
        : `  ${v.file}:${v.line}  [${v.kind}] ${v.matches.join(', ')}`)
      .join('\n')
    expect(violations, `Theme-token violations found:\n${detail}`).toHaveLength(0)
  })
})

describe('scanSkinFile', () => {
  const forbidden = new Map([['#1a1813', ['--admin-fg']]])

  it('flags literal colours in a plain stylesheet, reporting real line numbers', () => {
    const css = ['[data-ui] {', '  color: #1a1813;', '  border-color: #e5e7eb;', '  background: white;', '}', ''].join('\n')
    const hits = scanSkinFile(css, forbidden, 'skin.css')
    expect(hits.map((v) => [v.kind, v.line])).toEqual([
      ['inlined-token', 2],
      ['gray-style-hex', 3],
      ['gray-style-hex', 4],
    ])
  })

  it('accepts a stylesheet that only uses tokens', () => {
    expect(scanSkinFile('[data-ui] { color: var(--mood-text); }\n', forbidden, 'skin.css')).toEqual([])
  })
})
