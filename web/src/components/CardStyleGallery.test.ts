import { describe, it, expect, vi } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  getCardStyles: vi.fn().mockResolvedValue([
    { key: 'dominant', has_body: true },
    { key: 'glass', has_body: true },
    { key: 'minimal', has_body: false },
  ]),
  getComponentConfig: vi.fn().mockResolvedValue({
    values: { image_style: 'dominant' }, sources: {}, inherited: {},
  }),
}))

import CardStyleGallery from './CardStyleGallery.vue'

describe('CardStyleGallery', () => {
  it('renders a tile per catalog style and badges + selects the theme default', async () => {
    const wrapper = mount(CardStyleGallery, { props: { modelValue: '', theme: 'vanilla-base' } })
    await flushPromises()

    expect(wrapper.findAll('.csg-tile')).toHaveLength(3)
    // The default (dominant) is badged, and with no override it is selected.
    const dominant = wrapper.find('[data-style="dominant"]')
    expect(dominant.find('.csg-badge').exists()).toBe(true)
    expect(dominant.classes()).toContain('is-selected')
  })

  it('picking a non-default style emits it; picking the default clears the override', async () => {
    const wrapper = mount(CardStyleGallery, { props: { modelValue: '', theme: 'vanilla-base' } })
    await flushPromises()

    await wrapper.find('[data-style="glass"]').trigger('click')
    expect(wrapper.emitted('update:modelValue')?.[0]).toEqual(['glass'])

    // Picking the theme default means "inherit" → emits ''.
    await wrapper.find('[data-style="dominant"]').trigger('click')
    expect(wrapper.emitted('update:modelValue')?.[1]).toEqual([''])
  })

  it('shows a reset only when overridden, and reset emits empty', async () => {
    const wrapper = mount(CardStyleGallery, { props: { modelValue: 'glass', theme: 'vanilla-base' } })
    await flushPromises()

    const reset = wrapper.find('[data-testid="card-style-reset"]')
    expect(reset.exists()).toBe(true)
    // glass (the override) is the selected tile, not the default.
    expect(wrapper.find('[data-style="glass"]').classes()).toContain('is-selected')

    await reset.trigger('click')
    expect(wrapper.emitted('update:modelValue')?.[0]).toEqual([''])
  })
})
