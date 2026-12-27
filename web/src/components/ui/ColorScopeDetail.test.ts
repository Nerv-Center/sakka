import { expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ColorScopeDetail from './ColorScopeDetail.vue'

it('names each text field after its colour', () => {
  const w = mount(ColorScopeDetail, {
    props: { groupLabel: 'Site', colors: [{ name: 'bg', label: 'Background', value: '#fafafa' }, { name: 'fg', label: 'Foreground', value: '#222222' }] },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
  })
  expect(w.findAll('input').map(i => i.attributes('aria-label'))).toEqual(['Background', 'Foreground'])
})
