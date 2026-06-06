import { describe, it, expect } from 'vitest'
import { parseForbidden, scanFileText, collectViolations } from './check-theme-tokens.mjs'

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

// Doubles as the CI gate: the real source tree must stay clean.
describe('repository gate', () => {
  it('derives a non-empty forbidden set from the real tokens file', () => {
    const { forbidden } = collectViolations()
    expect(forbidden.size).toBeGreaterThan(0)
  })

  it('no component inlines an admin token light value (use var(--admin-*))', () => {
    const { violations } = collectViolations()
    const detail = violations
      .map((v) => `  ${v.file}:${v.line}  ${v.hex} -> ${v.tokens.map((t) => `var(${t})`).join('/')}`)
      .join('\n')
    expect(violations, `Inlined token values found:\n${detail}`).toHaveLength(0)
  })
})
