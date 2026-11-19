import { expect, it } from 'vitest'
import { config, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import ManagedManuscriptHead from './ManagedManuscriptHead.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]

function head(title = 'Harbour notes') {
  return mount(ManagedManuscriptHead, { props: { metadata: { ...documentFixture().metadata, title }, category: 'journal', readingMinutes: 1 } })
}

it('Enter in the title asks for the body and never adds a line break', async () => {
  const wrapper = head(), title = wrapper.get('textarea.article-title')
  const enter = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })
  title.element.dispatchEvent(enter)
  expect(enter.defaultPrevented).toBe(true)
  expect(wrapper.emitted('body')).toHaveLength(1)
  const shifted = new KeyboardEvent('keydown', { key: 'Enter', shiftKey: true, bubbles: true, cancelable: true })
  title.element.dispatchEvent(shifted)
  expect(shifted.defaultPrevented).toBe(true)
  expect(wrapper.emitted('edit')).toBeUndefined()
})

it('Enter while composing in the title is left to the input method', () => {
  const wrapper = head(), title = wrapper.get('textarea.article-title')
  const enter = new KeyboardEvent('keydown', { key: 'Enter', isComposing: true, bubbles: true, cancelable: true })
  title.element.dispatchEvent(enter)
  expect(enter.defaultPrevented).toBe(false)
  expect(wrapper.emitted('body')).toBeUndefined()
})

it('a title with line breaks becomes one line', async () => {
  const wrapper = head(), title = wrapper.get<HTMLTextAreaElement>('textarea.article-title')
  title.element.value = 'Harbour\nnotes\r\nand tides'
  await title.trigger('input')
  expect(wrapper.emitted('edit')).toEqual([[{ title: 'Harbour notes and tides' }]])
  expect(title.element.value).toBe('Harbour notes and tides')
})

it('the summary keeps its line breaks', async () => {
  const wrapper = head(), summary = wrapper.get<HTMLTextAreaElement>('textarea.article-summary')
  summary.element.value = 'One\ntwo'
  await summary.trigger('input')
  expect(wrapper.emitted('edit')).toEqual([[{ summary: 'One\ntwo' }]])
})
