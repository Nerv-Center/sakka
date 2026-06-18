import { describe, it, expect } from 'vitest'
import {
  composeCardCss, splitCardCss, buildDimensionsBlock, rekeyCardCss, rekeySectionCss, hasManagedMarker, DEFAULT_DIMENSIONS,
  type CardDimensions,
} from './dimensionsCss'

describe('dimensionsCss', () => {
  it('composes user CSS + a clearly-marked managed block', () => {
    const dims: CardDimensions = { ratioW: 16, ratioH: 9, density: 'spacious' }
    const out = composeCardCss('.space-card--x { color: red; }', dims, 'x')
    expect(out).toContain('.space-card--x { color: red; }')
    expect(out).toContain('/* sakka:dimensions */')
    expect(out).toContain('/* /sakka:dimensions */')
    expect(out).toContain('.space-card--x .card-media { aspect-ratio: 16/9; }')
    expect(out).toContain('--card-min: 24rem')
    // The user CSS precedes the managed block.
    expect(out.indexOf('color: red')).toBeLessThan(out.indexOf('sakka:dimensions'))
  })

  it('round-trips dimensions through compose → split losslessly', () => {
    const cases: CardDimensions[] = [
      { ratioW: 1, ratioH: 1, density: 'compact' },
      { ratioW: 16, ratioH: 9, density: 'comfortable' },
      { ratioW: 3, ratioH: 4, density: 'spacious' },
      { ratioW: 21, ratioH: 9, density: 'comfortable' }, // arbitrary custom ratio
    ]
    for (const dims of cases) {
      const css = composeCardCss('.space-card--k { font-weight: 600; }', dims, 'k')
      const split = splitCardCss(css)
      expect(split.dimensions).toEqual(dims)
      // The hand-written CSS survives, the managed block is stripped from it.
      expect(split.userCss).toContain('font-weight: 600')
      expect(split.userCss).not.toContain('sakka:dimensions')
      expect(split.userCss).not.toContain('aspect-ratio')
    }
  })

  it('leaves legacy CSS (no managed block) untouched, defaults the dimensions', () => {
    const legacy = '.space-card--chapter { background: #e7e1d2; }\n.space-card--chapter .card-title { position: absolute; }'
    const split = splitCardCss(legacy)
    expect(split.dimensions).toEqual(DEFAULT_DIMENSIONS)
    // No marker present → the full CSS is the user's, byte-for-byte (trailing ws aside).
    expect(split.userCss).toBe(legacy)
  })

  it('save → load → re-save is idempotent (Style CSS is not duplicated)', () => {
    const dims: CardDimensions = { ratioW: 3, ratioH: 4, density: 'comfortable' }
    const first = composeCardCss('.space-card--k { color: blue; }', dims, 'k')
    const reloaded = splitCardCss(first)
    const second = composeCardCss(reloaded.userCss, reloaded.dimensions, 'k')
    // A second round-trip yields the same managed-block output and a single
    // copy of the user CSS — no accumulation.
    expect(second).toBe(first)
    expect(second.match(/sakka:dimensions \*\//g)).toHaveLength(2) // BEGIN + END once each
    expect(second.match(/color: blue/g)).toHaveLength(1)
  })

  it('strips only the first managed block, so an anomalous extra is not lost', () => {
    const dims: CardDimensions = { ratioW: 16, ratioH: 9, density: 'comfortable' }
    const first = composeCardCss('.x{color:red}', dims, 'x')
    // A second managed block (shouldn't normally happen, but a hand-merged theme
    // file could). The reader must take dims from the first and keep the rest.
    const doubled = `${first}\n/* sakka:dimensions */\n.x .card-media { aspect-ratio: 1/1; }\n/* /sakka:dimensions */\n`
    const split = splitCardCss(doubled)
    expect(split.dimensions).toEqual(dims) // read from the FIRST block
    expect(split.userCss).toContain('color:red') // user CSS survives
    expect(split.userCss).toContain('aspect-ratio: 1/1') // 2nd block survives, not silently dropped
  })

  it('buildDimensionsBlock keys the selector to the card', () => {
    const block = buildDimensionsBlock({ ratioW: 1, ratioH: 1, density: 'compact' }, 'mychapter')
    expect(block).toContain('.space-card--mychapter .card-media')
    expect(block).toContain('--card-min: 14rem')
    expect(block).toContain('density: compact')
  })

  describe('hasManagedMarker', () => {
    it('detects the managed dimensions markers in hand-written CSS', () => {
      expect(hasManagedMarker('.space-card--x { color: red; }')).toBe(false)
      // The BEGIN marker alone trips it (would corrupt the split on reload).
      expect(hasManagedMarker('.x{}\n/* sakka:dimensions */\n.y{}')).toBe(true)
      // The END marker too.
      expect(hasManagedMarker('/* /sakka:dimensions */')).toBe(true)
    })

    it('does not false-positive on similar-but-different comments', () => {
      expect(hasManagedMarker('/* dimensions: see sakka docs */')).toBe(false)
      expect(hasManagedMarker('/* sakka card styling */')).toBe(false)
    })
  })

  describe('rekeyCardCss', () => {
    it('rewrites every old-key selector to the new key', () => {
      const css = '.space-card--old { color: red; }\n.space-card--old .card-title { font-weight: 700; }'
      const out = rekeyCardCss(css, 'old', 'new')
      expect(out).toBe('.space-card--new { color: red; }\n.space-card--new .card-title { font-weight: 700; }')
    })

    it('is a no-op when the key is unchanged or empty', () => {
      const css = '.space-card--k { color: red; }'
      expect(rekeyCardCss(css, 'k', 'k')).toBe(css)
      expect(rekeyCardCss(css, '', 'k')).toBe(css)
    })

    it('only rewrites the exact key token, not a prefix match', () => {
      // oldKey "fo" must NOT rewrite ".space-card--foo".
      const css = '.space-card--foo { color: red; }'
      expect(rekeyCardCss(css, 'fo', 'bar')).toBe(css)
    })

    it('handles hyphen/underscore keys and descendant selectors', () => {
      const css = '.space-card--my-card .card-body,\n.space-card--my-card:hover { opacity: 1; }'
      const out = rekeyCardCss(css, 'my-card', 'preview')
      expect(out).toBe('.space-card--preview .card-body,\n.space-card--preview:hover { opacity: 1; }')
    })
  })

  describe('rekeySectionCss', () => {
    it('rewrites every old-key selector to the new key', () => {
      const css = '.section--old { display: grid; }\n.section--old .item-title { font-weight: 700; }'
      const out = rekeySectionCss(css, 'old', 'new')
      expect(out).toBe('.section--new { display: grid; }\n.section--new .item-title { font-weight: 700; }')
    })

    it('is a no-op when the key is unchanged or empty', () => {
      const css = '.section--k { display: flex; }'
      expect(rekeySectionCss(css, 'k', 'k')).toBe(css)
      expect(rekeySectionCss(css, '', 'k')).toBe(css)
    })

    it('only rewrites the exact key token, not a prefix match', () => {
      // oldKey "ed" must NOT rewrite ".section--editorial".
      const css = '.section--editorial { display: grid; }'
      expect(rekeySectionCss(css, 'ed', 'bar')).toBe(css)
    })

    it('handles hyphen/underscore keys and descendant selectors', () => {
      const css = '.section--my-grid .item-card,\n.section--my-grid:hover { opacity: 1; }'
      const out = rekeySectionCss(css, 'my-grid', 'preview')
      expect(out).toBe('.section--preview .item-card,\n.section--preview:hover { opacity: 1; }')
    })

    it('does not touch the card hook (.space-card--) — distinct namespace', () => {
      // A section editor never emits .space-card-- rules, but if mixed CSS were
      // present, rekeying the section key must leave the card hook intact.
      const css = '.section--k {}\n.space-card--k {}'
      expect(rekeySectionCss(css, 'k', 'new')).toBe('.section--new {}\n.space-card--k {}')
    })
  })
})
