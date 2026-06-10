import { describe, it, expect } from 'vitest'
import type { DecorationLayer } from '@/types/decoration'
import { createWallpaperLayer, createFloatingLayer } from '@/types/decoration'

/**
 * Replicates the decoFingerprint logic from FixturePreview.
 * Structural rebuilds happen only when this fingerprint changes.
 */
function decoFingerprint(layers: DecorationLayer[]): string {
  return layers.map(l => `${l.id}:${l.placement}:${l.url}:${l.visible}`).join('|')
}

describe('FixturePreview double-buffer', () => {
  describe('decoFingerprint — structural vs CSS-only changes', () => {
    const base: DecorationLayer[] = [
      createWallpaperLayer('l1', '/media/a.jpg', 'a.jpg'),
      createFloatingLayer('l2', '/media/b.png', 'b.png'),
    ]

    it('same layers produce same fingerprint', () => {
      const fp1 = decoFingerprint(base)
      const fp2 = decoFingerprint(base)
      expect(fp1).toBe(fp2)
    })

    it('changing opacity does NOT change fingerprint (CSS-only → inject)', () => {
      const modified = base.map(l =>
        l.id === 'l1' ? { ...l, opacity: 50 } as DecorationLayer : l,
      )
      expect(decoFingerprint(modified)).toBe(decoFingerprint(base))
    })

    it('changing position does NOT change fingerprint (CSS-only → inject)', () => {
      const modified = base.map(l =>
        l.id === 'l2' ? { ...l, x: 99, y: 10 } as DecorationLayer : l,
      )
      expect(decoFingerprint(modified)).toBe(decoFingerprint(base))
    })

    it('changing size does NOT change fingerprint (CSS-only → inject)', () => {
      const modified = base.map(l =>
        l.id === 'l1' ? { ...l, size: 'contain' } as DecorationLayer : l,
      )
      expect(decoFingerprint(modified)).toBe(decoFingerprint(base))
    })

    it('changing blend mode does NOT change fingerprint (CSS-only → inject)', () => {
      const modified = base.map(l =>
        l.id === 'l1' ? { ...l, blend: 'multiply' } as DecorationLayer : l,
      )
      expect(decoFingerprint(modified)).toBe(decoFingerprint(base))
    })

    it('changing scale/rotation does NOT change fingerprint (CSS-only → inject)', () => {
      const modified = base.map(l =>
        l.id === 'l2' ? { ...l, scale: 2.5, rotate: -45 } as DecorationLayer : l,
      )
      expect(decoFingerprint(modified)).toBe(decoFingerprint(base))
    })

    it('adding a layer DOES change fingerprint (structural → rebuild)', () => {
      const added = [...base, createWallpaperLayer('l3', '/media/c.jpg', 'c.jpg')]
      expect(decoFingerprint(added)).not.toBe(decoFingerprint(base))
    })

    it('removing a layer DOES change fingerprint (structural → rebuild)', () => {
      const removed = [base[0]!]
      expect(decoFingerprint(removed)).not.toBe(decoFingerprint(base))
    })

    it('reordering layers DOES change fingerprint (structural → rebuild)', () => {
      const reordered = [base[1]!, base[0]!]
      expect(decoFingerprint(reordered)).not.toBe(decoFingerprint(base))
    })

    it('toggling visibility DOES change fingerprint (structural → rebuild)', () => {
      const hidden = base.map(l =>
        l.id === 'l1' ? { ...l, visible: false } as DecorationLayer : l,
      )
      expect(decoFingerprint(hidden)).not.toBe(decoFingerprint(base))
    })

    it('changing URL DOES change fingerprint (structural → rebuild)', () => {
      const newUrl = base.map(l =>
        l.id === 'l1' ? { ...l, url: '/media/different.jpg' } as DecorationLayer : l,
      )
      expect(decoFingerprint(newUrl)).not.toBe(decoFingerprint(base))
    })

    it('switching placement DOES change fingerprint (structural → rebuild)', () => {
      const switched = base.map(l =>
        l.id === 'l1' ? { ...createFloatingLayer('l1', l.url, l.filename) } : l,
      )
      expect(decoFingerprint(switched)).not.toBe(decoFingerprint(base))
    })

    it('empty array has empty fingerprint', () => {
      expect(decoFingerprint([])).toBe('')
    })
  })
})
