import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { PageSection } from '@/api/page-editor'
import ColorSeedInput from '@/components/ui/ColorSeedInput.vue'
import SectionBand from './SectionBand.vue'

const band = (values: Partial<PageSection['band']> = {}): PageSection['band'] =>
  ({ full_bleed: false, sticky: false, sticky_height: '', background_color: '', background_image: '', ...values })

function render(modelValue = band()) {
  return mount(SectionBand, {
    props: { modelValue, theme: 'vanilla-base' },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { ChromePicker: true, MediaPickerModal: true } },
  })
}

async function typeColor(wrapper: ReturnType<typeof render>, value: string) {
  const input = wrapper.get('.color-seed-input input[type="text"]')
  await input.setValue(value)
  await input.trigger('blur')
}

const colors = (wrapper: ReturnType<typeof render>) =>
  (wrapper.emitted('update:modelValue') ?? []).map(([value]) => (value as PageSection['band']).background_color)

describe('section band background color', () => {
  it('uses the shared color input, not a plain text or native color field', () => {
    const wrapper = render(band({ background_color: '#3366ff' }))
    expect(wrapper.findComponent(ColorSeedInput).props('modelValue')).toBe('#3366ff')
    expect(wrapper.find('input[type="color"]').exists()).toBe(false)
  })

  it('names the color field after the band background color', () => {
    const wrapper = render()
    expect(wrapper.get('.color-seed-input input[type="text"]').attributes('aria-label')).toBe('Background color')
  })

  it('shows one error for an invalid color and keeps it out of the section', async () => {
    const wrapper = render()
    await typeColor(wrapper, 'light blue')
    const errors = wrapper.findAll('[role="alert"]')
    expect(errors.map(error => error.text())).toEqual(['Enter a color such as #3366ff'])
    expect(wrapper.get('.color-seed-input input[type="text"]').attributes('aria-invalid')).toBe('true')
    expect(colors(wrapper)).toEqual([])
  })

  it('clears the error once the color is valid', async () => {
    const wrapper = render()
    await typeColor(wrapper, 'light blue')
    await typeColor(wrapper, '#3366ff')
    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    expect(colors(wrapper)).toContain('#3366ff')
  })

  it('accepts the color forms the page accepts', async () => {
    const wrapper = render()
    for (const value of ['navy', '#36f', '#3366ff80']) await typeColor(wrapper, value)
    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    expect(colors(wrapper)).toEqual(['navy', '#36f', '#3366ff80'])
  })

  it('removes the color when the field is emptied', async () => {
    const wrapper = render(band({ background_color: '#3366ff' }))
    await typeColor(wrapper, '')
    expect(colors(wrapper)).toContain('')
    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
  })
})
