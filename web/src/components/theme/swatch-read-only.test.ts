import { describe, it, expect } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ColorScopeDetail from '@/components/ui/ColorScopeDetail.vue'
import ManifestField from './ManifestField.vue'
import VarFieldList from './VarFieldList.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// A swatch opens the colour picker. On a read-only theme the picker does not
// open, so the swatch is disabled and leaves the Tab order.
describe('colour swatches on a read-only theme', () => {
  for (const readOnly of [true, false]) {
    it(`ColorScopeDetail ${readOnly ? 'disables' : 'enables'} its swatches`, () => {
      const w = mount(ColorScopeDetail, {
        props: { groupLabel: 'Site', colors: [{ name: 'accent', label: 'Accent', value: '#336699' }], readOnly },
      })
      expect(w.get('button[aria-label]').attributes('disabled')).toBe(readOnly ? '' : undefined)
    })

    it(`ManifestField ${readOnly ? 'disables' : 'enables'} its swatch`, () => {
      const w = mount(ManifestField, {
        props: { field: { varName: 'accent', label: 'Accent', spec: { control: 'color' } }, value: '#336699', readOnly },
      })
      expect(w.get('button').attributes('disabled')).toBe(readOnly ? '' : undefined)
    })

    it(`VarFieldList ${readOnly ? 'disables' : 'enables'} its swatch`, () => {
      const w = mount(VarFieldList, {
        props: { vars: [{ name: 'accent', value: '#336699', kind: 'color' }], readOnly, hasDecoImage: false },
      })
      expect(w.get('button[data-swatch="accent"]').attributes('disabled')).toBe(readOnly ? '' : undefined)
    })
  }
})
