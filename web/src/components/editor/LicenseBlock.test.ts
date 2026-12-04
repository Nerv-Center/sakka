import { describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { ref } from 'vue'
import en from '@/i18n/locales/en.json'
import LicenseBlock from './LicenseBlock.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'

vi.mock('@/composables/useEditorState', () => ({
  useEditorState: () => ({
    license: ref(null),
    selectedSpace: ref('drafts'),
    allSpaces: ref([]),
    siteConfig: ref({ default_license: 'CC-BY-4.0' }),
  }),
}))

function render(zone: 'header' | 'panel') {
  return mount(LicenseBlock, {
    props: { zone },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { LicensePicker: true } },
  })
}

describe('LicenseBlock default license', () => {
  it('names the effective license in the header', () => {
    expect(render('header').text()).toBe('Default (CC BY 4.0)')
  })

  it('names the effective license in the picker placeholder', () => {
    const w = render('panel')
    expect(w.findComponent(LicensePicker).props('placeholder')).toBe('Default (CC BY 4.0)')
  })
})
