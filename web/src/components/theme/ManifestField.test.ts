import { describe, it, expect } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ManifestField from './ManifestField.vue'
import type { EditableToken } from '@/api/client'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

function mountField(varName: string, spec: EditableToken, value: string) {
  return mount(ManifestField, {
    props: { field: { varName, label: 'L', spec }, value, readOnly: false },
  })
}

describe('ManifestField — select', () => {
  it('a font select matches the leading family and replaces it, keeping the fallback chain', async () => {
    const w = mountField(
      'font-display',
      { control: 'select', options: ['Inter', 'Georgia'] },
      '"Inter", -apple-system, sans-serif',
    )
    // The current value is a full stack; the leading family is the selected option.
    expect((w.find('select').element as HTMLSelectElement).value).toBe('Inter')

    await w.find('select').setValue('Georgia')
    expect(w.emitted('update')?.[0]).toEqual(['font-display', 'Georgia, -apple-system, sans-serif'])
  })

  it('quotes a multi-word family when replacing the leading family', async () => {
    const w = mountField(
      'font-display',
      { control: 'select', options: ['Inter', 'Space Grotesk'] },
      '"Inter", sans-serif',
    )
    await w.find('select').setValue('Space Grotesk')
    expect(w.emitted('update')?.[0]).toEqual(['font-display', '"Space Grotesk", sans-serif'])
  })

  it('a plain (non-stack) select emits the chosen option verbatim', async () => {
    const w = mountField('display-weight', { control: 'select', options: ['400', '700'] }, '700')
    expect((w.find('select').element as HTMLSelectElement).value).toBe('700')

    await w.find('select').setValue('400')
    expect(w.emitted('update')?.[0]).toEqual(['display-weight', '400'])
  })
})

describe('ManifestField — select option labels', () => {
  it('shows display labels for density and monospace, and capitalises other raw values', () => {
    const density = mountField('density', { control: 'select', options: ['compact', 'comfy', 'spacious'] }, 'comfy')
    expect(density.findAll('option').map(o => o.text())).toEqual(['Compact', 'Comfortable', 'Spacious'])
    expect(density.findAll('option').map(o => o.element.value)).toEqual(['compact', 'comfy', 'spacious'])

    const font = mountField('font-meta', { control: 'select', options: ['ui-monospace', 'IBM Plex Mono', 'system-ui'] }, 'ui-monospace')
    expect(font.findAll('option').map(o => o.text())).toEqual(['Monospace', 'IBM Plex Mono', 'System-ui'])
  })

  it('does not print the CSS variable name beside the label', () => {
    const w = mountField('accent', { control: 'color' }, '#ff0000')
    expect(w.text()).not.toContain('--accent')
  })
})

describe('ManifestField — range', () => {
  it('emits the slider number with the value unit (px)', async () => {
    const w = mountField('radius', { control: 'range', min: '0', max: '20px', step: '1px' }, '8px')
    const slider = w.find('input[type=range]')
    expect((slider.element as HTMLInputElement).value).toBe('8')

    await slider.setValue('12')
    expect(w.emitted('update')?.[0]).toEqual(['radius', '12px'])
  })

  it('preserves a rem unit', async () => {
    const w = mountField(
      'font-size-body',
      { control: 'range', min: '0.875rem', max: '1.25rem', step: '0.025rem' },
      '1.05rem',
    )
    await w.find('input[type=range]').setValue('1.1')
    expect(w.emitted('update')?.[0]).toEqual(['font-size-body', '1.1rem'])
  })
})

describe('ManifestField — text', () => {
  it('emits raw text (e.g. the ornament glyph)', async () => {
    const w = mountField('ornament', { control: 'text' }, '#')
    const input = w.find('input[type=text]')
    ;(input.element as HTMLInputElement).value = '$'
    await input.trigger('change')
    expect(w.emitted('update')?.[0]).toEqual(['ornament', '$'])
  })
})
