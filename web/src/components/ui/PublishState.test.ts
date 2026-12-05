import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import PublishState from './PublishState.vue'

const i18n = createI18n({ legacy: false, locale: 'en', messages: { en } })
const state = (dirty: boolean, failed: boolean) =>
  mount(PublishState, { props: { dirty, failed }, global: { plugins: [i18n] } }).get('[data-testid="publish-state"]')

describe('PublishState', () => {
  it('reads Published when nothing is pending', () => {
    const el = state(false, false)
    expect(el.text()).toBe('Published')
    expect(el.attributes('role')).toBe('status')
  })

  it('reads Unpublished changes when edited', () => {
    expect(state(true, false).text()).toBe('Unpublished changes')
  })

  it('reads the publish failure, and it wins over unpublished changes', () => {
    expect(state(true, true).text()).toBe('Publish failed. The previous version is still live.')
    expect(state(false, true).text()).toBe('Publish failed. The previous version is still live.')
  })
})
