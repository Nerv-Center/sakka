import { expect, it } from 'vitest'
import { config, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ManagedEditorNotice from './ManagedEditorNotice.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]

it('renders nothing without a message', () => {
  expect(mount(ManagedEditorNotice, { props: { message: '' } }).find('.editor-notice').exists()).toBe(false)
})

it('shows the message with the conflict and retry actions it is given', async () => {
  const wrapper = mount(ManagedEditorNotice, { props: { message: 'Newer saved version available', conflict: true, pending: true, retryDisabled: true } })
  expect(wrapper.find('.editor-notice[role="status"] > span').text()).toBe('Newer saved version available')
  const buttons = wrapper.findAll('button')
  expect(buttons.map(button => button.text())).toEqual(['Versions', 'Keep my changes', 'Retry'])
  expect(buttons[2]!.attributes('disabled')).toBeDefined()
  await wrapper.setProps({ retryDisabled: false })
  for (const button of buttons) await button.trigger('click')
  expect([wrapper.emitted('versions'), wrapper.emitted('keep'), wrapper.emitted('retry')].map(events => events?.length)).toEqual([1, 1, 1])
})

it('names the failed storage operation in the details', () => {
  const wrapper = mount(ManagedEditorNotice, { props: { message: 'Recovery could not be saved.',
    recovery: { operation: 'save', saved: false, error: new Error('Quota exceeded'), fallback: { saved: true, storage: 'memory' } } } })
  expect(wrapper.findAll('details p').map(paragraph => paragraph.text())).toEqual(['Operation: save', 'Quota exceeded', 'Available only in this tab.'])
  expect(wrapper.findAll('button')).toHaveLength(0)
})
