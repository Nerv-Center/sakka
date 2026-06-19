import { mount } from '@vue/test-utils'
import { vi, it, expect, describe } from 'vitest'
import HeroStyleGallery from './HeroStyleGallery.vue'

vi.mock('@/api/client', () => ({
  getHeroStyles: vi.fn().mockResolvedValue([
    ['focus', 'focus'],
    ['carousel', 'carousel'],
  ]),
}))

describe('HeroStyleGallery', () => {
  it('renders a tile per hero style', async () => {
    const w = mount(HeroStyleGallery, {
      props: { modelValue: 'focus', theme: 'vanilla-base' },
    })
    await new Promise((r) => setTimeout(r))
    expect(w.findAll('.ssg-tile').length).toBe(2)
  })

  it('marks the selected tile', async () => {
    const w = mount(HeroStyleGallery, {
      props: { modelValue: 'focus', theme: 'vanilla-base' },
    })
    await new Promise((r) => setTimeout(r))
    const tiles = w.findAll('.ssg-tile')
    expect(tiles.at(0)?.classes()).toContain('is-selected')
    expect(tiles.at(1)?.classes()).not.toContain('is-selected')
  })

  it('emits update:modelValue on tile click', async () => {
    const w = mount(HeroStyleGallery, {
      props: { modelValue: 'focus', theme: 'vanilla-base' },
    })
    await new Promise((r) => setTimeout(r))
    await w.findAll('.ssg-tile').at(1)?.trigger('click')
    expect(w.emitted('update:modelValue')?.at(0)).toEqual(['carousel'])
  })
})
