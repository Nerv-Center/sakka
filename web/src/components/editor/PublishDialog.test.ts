import { afterEach, expect, it } from 'vitest'
import { mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import PublishDialog from './PublishDialog.vue'

const wrappers: VueWrapper[] = []
afterEach(() => { wrappers.splice(0).forEach(wrapper => wrapper.unmount()); document.body.innerHTML = '' })
function mountDialog(props: { title: string; postTitle: string; busy: boolean; audience?: { space: string; visibility: string } }) {
  const wrapper = mount(PublishDialog, { props, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] }, attachTo: document.body })
  wrappers.push(wrapper)
  return wrapper
}
const button = (wrapper: VueWrapper, name: string) => wrapper.findAll('.modal-actions button').find(item => item.text() === name)!

it('emits the typed note', async () => {
  const wrapper = mountDialog({ title: 'Publish changes', postTitle: 'Night shifts', busy: false })
  expect(wrapper.get('h2').text()).toBe('Publish changes')
  expect(wrapper.get('.publish-article-title').text()).toBe('Night shifts')
  await wrapper.get('textarea').setValue('Fixed the night shift times')
  await button(wrapper, 'Publish').trigger('click')
  expect(wrapper.emitted('publish')).toEqual([['Fixed the night shift times']])
  await button(wrapper, 'Cancel').trigger('click')
  expect(wrapper.emitted('close')).toHaveLength(1)
})

it('limits the note to 500 characters', () => {
  const wrapper = mountDialog({ title: 'Publish article', postTitle: 'Night shifts', busy: false })
  expect(wrapper.get('label').text()).toBe('Version note (optional)')
  expect(wrapper.get('label textarea').attributes('maxlength')).toBe('500')
})

it('cannot publish while busy', async () => {
  const wrapper = mountDialog({ title: 'Publish article', postTitle: 'Night shifts', busy: true })
  expect(button(wrapper, 'Publish').attributes('disabled')).toBeDefined()
})

it.each([
  ['public', 'Public', 'Your article will be visible to everyone.'],
  ['unlisted', 'Unlisted', 'Anyone with the address can read this article.'],
  ['private', 'Private', 'Only people with access can read this article.'],
])('a first publish shows the space and %s visibility above the note', (visibility, label, sentence) => {
  const wrapper = mountDialog({ title: 'Publish article', postTitle: 'Night shifts', busy: false, audience: { space: 'Fortress Notes', visibility } })
  expect(wrapper.get('h2').text()).toBe('Publish article')
  expect(wrapper.findAll('dt').map(item => item.text())).toEqual(['Space', 'Visibility', 'Publish'])
  expect(wrapper.findAll('dd').map(item => item.text())).toEqual(['Fortress Notes', label, 'Now'])
  expect(wrapper.get('.publish-audience').text()).toBe(sentence)
  const order = Array.from((wrapper.element as Element).querySelectorAll('dl, .publish-audience, label'), item => item.tagName.toLowerCase())
  expect(order).toEqual(['dl', 'p', 'label'])
})

it('Publish changes shows the title and the note only', () => {
  const wrapper = mountDialog({ title: 'Publish changes', postTitle: 'Night shifts', busy: false })
  expect(wrapper.find('dl').exists()).toBe(false)
  expect(wrapper.find('.publish-audience').exists()).toBe(false)
  expect(wrapper.get('.publish-article-title').text()).toBe('Night shifts')
  expect(wrapper.get('label').text()).toBe('Version note (optional)')
})
