import { describe, it, expect } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import ErrorBanner from './ErrorBanner.vue'

describe('ErrorBanner', () => {
  it('lists details under the message', () => {
    const w = mount(ErrorBanner, { props: { message: '2 posts could not be deleted.', details: ['A title: Locked', 'B title: Not found'] } })
    expect(w.text()).toContain('2 posts could not be deleted.')
    expect(w.findAll('li').map(li => li.text())).toEqual(['A title: Locked', 'B title: Not found'])
    expect(w.find('ul').text()).not.toContain('2 posts could not be deleted.')
  })

  it('renders no list without details', () => {
    const w = mount(ErrorBanner, { props: { message: 'Could not load posts.' } })
    expect(w.text()).toContain('Could not load posts.')
    expect(w.find('ul').exists()).toBe(false)
    expect(w.find('li').exists()).toBe(false)
  })
})
