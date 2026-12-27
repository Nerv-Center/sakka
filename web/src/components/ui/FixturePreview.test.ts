import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import type { DecorationLayer } from '@/types/decoration'
import { createWallpaperLayer, createFloatingLayer } from '@/types/decoration'
import FixturePreview from './FixturePreview.vue'
import { rememberMediaUrls } from '@/composables/useMediaUrls'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

const global = { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] }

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

// The preview posts its built document to /api/preview/html; capture that body
// to assert the fixture markup. Other fetches (home-spaces fragment) return an
// empty html payload so onMounted resolves cleanly.
describe('FixturePreview in-preview theme toggle', () => {
  let bodies: string[]

  beforeEach(() => {
    bodies = []
    vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
      if (typeof url === 'string' && url.includes('/api/preview/html')) {
        if (init?.body) {
          try { bodies.push(JSON.parse(init.body as string).html ?? '') } catch { /* ignore */ }
        }
        return new Response(JSON.stringify({ token: 't' }), {
          status: 200, headers: { 'Content-Type': 'application/json' },
        })
      }
      return new Response(JSON.stringify({ html: '' }), {
        status: 200, headers: { 'Content-Type': 'application/json' },
      })
    }))
  })
  afterEach(() => { vi.unstubAllGlobals() })

  async function settle() {
    await flushPromises()
    await new Promise(r => setTimeout(r, 0))
    await flushPromises()
  }

  it('shows decoration layers with the listed address of their files', async () => {
    const url = 'https://s3.example/bucket/leaf.png?X-Amz-Signature=abc'
    rememberMediaUrls([{ name: 'leaf.png', url }])
    const w = mount(FixturePreview, { global, props: { theme: 'vanilla-base', decoLayers: [createFloatingLayer('leaf', '/media/leaf.png', 'leaf.png')] } })
    await settle()
    expect(bodies.at(-1)).toContain(`<img src="${url}"`)
    w.unmount()
  })

  it('gives the header theme toggle an id so theme.js (getElementById) binds it', async () => {
    const w = mount(FixturePreview, { global, props: { theme: 'vanilla-base' } })
    await settle()
    expect(bodies.at(-1)).toContain('id="theme-toggle"')
    w.unmount()
  })

  it('omits the in-preview toggle when the consumer owns mode (modeControlled)', async () => {
    const w = mount(FixturePreview, { global, props: { theme: 'vanilla-base', modeControlled: true } })
    await settle()
    expect(bodies.at(-1)).not.toContain('theme-toggle')
    w.unmount()
  })
})


describe('FixturePreview layout samples', () => {
  afterEach(() => vi.unstubAllGlobals())
  it('follows a controlled sample and keeps editor CSS out of the rendered site', async () => {
    const bodies: string[] = []
    vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
      if (url.includes('/api/preview/html') && init?.body) bodies.push(JSON.parse(init.body as string).html)
      return new Response(JSON.stringify({ token: 'sample', html: '<section><div class="space-grid"><a class="space-card">Server card</a></div></section>' }))
    }))
    const w = mount(FixturePreview, { global, props: { tab: 'blog', allowedTabs: ['blog', 'cards'], customCss: '.custom { color: red; }' } })
    await flushPromises()
    expect(bodies.at(-1)).not.toContain('@container fixture-preview')
    await w.setProps({ tab: 'cards' })
    await flushPromises()
    expect(bodies.at(-1)).toContain('Server card')
    expect(bodies.at(-1)).not.toContain('Recent Posts')
    expect(w.text()).not.toContain('Invitation')
    w.unmount()
  })
})

describe('FixturePreview toggle titles', () => {
  afterEach(() => vi.unstubAllGlobals())
  it('come from the locale file', () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}')))
    const fixturePreview = { toggleHeader: 'Header (xx)', toggleContent: 'Content (xx)', toggleFooter: 'Footer (xx)', containedWidth: 'Width (xx)' }
    const messages = { xx: { ...en, ui: { ...en.ui, fixturePreview } } }
    const wrapper = mount(FixturePreview, {
      global: { plugins: [createI18n({ legacy: false, locale: 'xx', messages: messages as never })] },
    })
    expect(wrapper.findAll('.preview-toggle').map(b => b.attributes('title'))).toEqual(Object.values(fixturePreview))
    wrapper.unmount()
  })
})
