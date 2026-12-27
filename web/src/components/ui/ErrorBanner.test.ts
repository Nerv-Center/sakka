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

  it('renders an action given in the slot next to the message', () => {
    const w = mount(ErrorBanner, { props: { message: 'Not saved.' }, slots: { default: '<button class="action">Retry</button>' } })
    expect(w.get('.action').text()).toBe('Retry')
    expect(w.text()).toContain('Not saved.')
  })

  // Without a type it would be a form's first submit button, which Enter in a field presses.
  it('has a Dismiss button that does not submit a form', () => {
    const w = mount(ErrorBanner, { props: { message: 'Not saved.' } })
    expect(w.get('button').attributes('type')).toBe('button')
  })

  it('renders no list without details', () => {
    const w = mount(ErrorBanner, { props: { message: 'Could not load posts.' } })
    expect(w.text()).toContain('Could not load posts.')
    expect(w.find('ul').exists()).toBe(false)
    expect(w.find('li').exists()).toBe(false)
  })

  it('announces a warning as a status', () => {
    const w = mount(ErrorBanner, { props: { message: '2 files are still private.', tone: 'warning' } })
    expect(w.get('[role="status"]').text()).toContain('2 files are still private.')
    expect(w.classes()).toContain('text-admin-warning-text')
  })
})
