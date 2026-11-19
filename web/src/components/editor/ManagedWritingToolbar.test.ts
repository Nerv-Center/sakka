import { expect, it } from 'vitest'
import { config, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ManagedWritingToolbar from './ManagedWritingToolbar.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]

it('the paragraph style control shows the style of the block holding the caret', async () => {
  const wrapper = mount(ManagedWritingToolbar, { props: { mode: 'visual', blockStyle: 'h2' } })
  const style = wrapper.get<HTMLSelectElement>('select')
  expect(style.element.value).toBe('h2')
  await wrapper.setProps({ blockStyle: 'paragraph' })
  expect(style.element.value).toBe('paragraph')
})

it('a chosen style is sent and the control keeps showing the caret block until that block changes', async () => {
  const wrapper = mount(ManagedWritingToolbar, { props: { mode: 'visual', blockStyle: 'paragraph' } })
  const style = wrapper.get<HTMLSelectElement>('select')
  await style.setValue('h3')
  expect(wrapper.emitted('command')).toEqual([['h3']])
  // A refused change leaves the block as it was.
  expect(style.element.value).toBe('paragraph')
  await wrapper.setProps({ blockStyle: 'h3' })
  expect(style.element.value).toBe('h3')
})
