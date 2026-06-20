import { describe, it, expect } from 'vitest'
import { renderHeroPreview, escHtml } from './renderHeroPreview'

const ITEMS = [
  { title: 'Lead Post', summary: 'sum', cover: '/media/a.jpg', kicker: 'travel', link: '/b/x/a/', date: '2026-06-20' },
  { title: 'Second', date: '2026-06-19', link: '/b/x/b/' },
  { title: 'Third', date: '2026-06-18', link: '/b/x/c/' },
]

describe('renderHeroPreview', () => {
  it('focus mode renders lead + np-index marquee sidebar', () => {
    const html = renderHeroPreview({ hero_style: 'focus', sidebar_bg: 'solid' }, ITEMS, 'focus', 'My Site')
    expect(html).toContain('hero-stage')
    expect(html).toContain('hero--focus')
    expect(html).toContain('focus-lead')
    expect(html).toContain('focus-side solid')          // sidebar_bg=solid
    expect(html).toContain('np-index')
    expect(html).toContain('np-reveal')                  // marquee band present
    expect(html).toContain('Lead Post')
    expect(html).toContain('My Site')                    // brand in side-head
  })

  it('carousel mode renders sakka-carousel slides', () => {
    const html = renderHeroPreview({ hero_style: 'carousel' }, ITEMS, 'carousel', 'My Site')
    expect(html).toContain('sakka-carousel')
    expect(html).toContain('carousel-slide')
    expect(html).toContain('Lead Post')
  })

  it('renders the mascot wrapper only when decorator + hero_image are set', () => {
    const withMascot = renderHeroPreview(
      { hero_style: 'focus', decorator: 'rune', hero_image: 'm.png', mascot_size: 'xl', mascot_layer: 'front', mascot_anchor: 'right', mascot_flip: true },
      ITEMS, 'focus', 'My Site')
    expect(withMascot).toContain('hero-deco--rune')
    expect(withMascot).toContain('hero-deco-image m-xl m-front m-anchor-right m-flip')
    expect(withMascot).toContain('mascot-photo')
    const noMascot = renderHeroPreview({ hero_style: 'focus' }, ITEMS, 'focus', 'My Site')
    expect(noMascot).not.toContain('hero-deco-image')
  })

  it('renders the top-bar only when top_bar is set', () => {
    const on = renderHeroPreview({ hero_style: 'focus', top_bar: true }, ITEMS, 'focus', 'My Site')
    expect(on).toContain('hero-topbar')
    expect(on).toContain('hero-brand')
    expect(on).toContain('My Site')
    const off = renderHeroPreview({ hero_style: 'focus' }, ITEMS, 'focus', 'My Site')
    expect(off).not.toContain('hero-topbar')
  })

  it('escapes HTML in item + brand text', () => {
    const html = renderHeroPreview({ hero_style: 'focus' }, [{ title: '<x>', link: '#' }], 'focus', '<b>')
    expect(html).not.toContain('<x>')
    expect(html).toContain('&lt;x&gt;')
  })
})
