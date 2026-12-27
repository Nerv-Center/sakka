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

it('Bold and Italic wait for selected text and keep the cursor in the text', async () => {
  const wrapper = mount(ManagedWritingToolbar, { props: { mode: 'visual', textSelected: false } })
  for (const name of ['Bold', 'Italic']) {
    const button = wrapper.get<HTMLButtonElement>(`button[aria-label="${name}"]`)
    expect(button.attributes('aria-disabled')).toBe('true')
    // A button with the disabled attribute would let the press move the focus out of the text.
    expect(button.element.disabled).toBe(false)
    const press = new MouseEvent('mousedown', { bubbles: true, cancelable: true })
    button.element.dispatchEvent(press)
    expect(press.defaultPrevented).toBe(true)
    await button.trigger('click')
  }
  expect(wrapper.emitted('command')).toBeUndefined()
  await wrapper.get('button[aria-label="Insert link"]').trigger('click')
  await wrapper.setProps({ textSelected: true })
  expect(wrapper.find('[aria-disabled]').exists()).toBe(false)
  await wrapper.get('button[aria-label="Bold"]').trigger('click')
  await wrapper.get('button[aria-label="Italic"]').trigger('click')
  expect(wrapper.emitted('command')).toEqual([['link'], ['bold'], ['italic']])
})

it('Escape closes the Insert menu wherever the focus is and returns the focus to its button', async () => {
  const wrapper = mount(ManagedWritingToolbar, { props: { mode: 'visual' }, attachTo: document.body })
  const button = wrapper.get<HTMLButtonElement>('button[aria-expanded]')
  await button.trigger('click')
  expect(wrapper.find('.insert-menu').exists()).toBe(true)
  // The button keeps the focus off itself on press, so the focus is still in the text.
  const outside = document.body.appendChild(document.createElement('textarea'))
  outside.focus()
  outside.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }))
  await wrapper.vm.$nextTick()
  expect(wrapper.find('.insert-menu').exists()).toBe(false)
  expect(button.attributes('aria-expanded')).toBe('false')
  expect(document.activeElement).toBe(button.element)
  outside.remove(); wrapper.unmount()
})
