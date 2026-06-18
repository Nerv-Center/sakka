import { describe, it, expect, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'

vi.mock('@/api/client', () => ({
  getCardStyles: vi.fn().mockResolvedValue([
    { key: 'dominant', has_body: true },
    { key: 'chapter', has_body: true },
  ]),
}))

import CardsConfig from './CardsConfig.vue'

describe('CardsConfig image_style', () => {
  it('offers catalog styles, not the stale enum', async () => {
    const w = mount(CardsConfig, {
      props: {
        config: { image_style: 'dominant' },
        activeGroup: 'image',
        theme: 'vanilla-base',
      },
    })
    await flushPromises()
    const txt = w.text()
    expect(txt).toContain('chapter')
    expect(txt).not.toContain('banner')
    expect(txt).not.toContain('cutout')
  })
})
