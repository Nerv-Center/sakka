import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import KindChip from './KindChip.vue'

const i18n = createI18n({ legacy: false, locale: 'en', messages: { en: { ...base, tagLists } } })

describe('KindChip', () => {
  const mountChip = (props: Record<string, unknown>) => mount(KindChip, { props: props as never, global: { plugins: [i18n] } })

  it('takes the fill, ink and line variables of its hue', () => {
    const chip = mountChip({ name: 'Animal', hue: 'green' })
    expect(chip.text()).toBe('Animal')
    expect(chip.classes()).toContain('kind-chip')
    expect(chip.attributes('style')).toContain('--kind-green-fill')
    expect(chip.attributes('style')).toContain('--kind-green-ink')
    expect(chip.attributes('style')).toContain('--kind-green-line')
  })

  it('draws a suggested chip with the dashed outline', () => {
    const chip = mountChip({ name: 'Animal', hue: 'teal', suggested: true })
    expect(chip.classes()).toContain('kind-chip-suggested')
    expect(chip.classes()).not.toContain('kind-chip')
  })

  it('falls back to grey for a hue it does not know', () => {
    expect(mountChip({ name: 'Odd', hue: 'mauve' }).attributes('data-hue')).toBe('grey')
  })

  it('has no remove button unless removable', () => {
    expect(mountChip({ name: 'Animal', hue: 'green' }).find('button').exists()).toBe(false)
  })

  it('emits remove from its own button, named after the chip', async () => {
    const chip = mountChip({ name: 'cat', hue: 'green', removable: true })
    await chip.get('button[aria-label="Remove cat"]').trigger('click')
    expect(chip.emitted('remove')).toHaveLength(1)
  })
})
