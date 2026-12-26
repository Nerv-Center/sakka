import { afterEach, describe, expect, it } from 'vitest'
import { mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ImageEditPanel from './ImageEditPanel.vue'
import ImageEditPopover from './ImageEditPopover.vue'

let wrapper: VueWrapper | undefined
const i18n = createI18n({ legacy: false, locale: 'en', messages: { en }, missingWarn: false, fallbackWarn: false })
afterEach(() => wrapper?.unmount())

describe.each([ImageEditPanel, ImageEditPopover])('image inspector', (component) => {
  it('changes only the chosen setting, retaining dimensions, alt and caption', async () => {
    const params = { filename: 'photo.jpg', width: '300px', height: '200px', caption: 'A caption', alt: 'A photo' }
    wrapper = mount(component, { props: { params, top: 20, left: 20 }, global: { plugins: [i18n], stubs: { Teleport: true } } })
    const center = wrapper.findAll('button').find(b => b.find('.i-sakka-img-align-center').exists() || b.text() === 'center')!
    await center.trigger('click')
    expect(wrapper.emitted('update')?.at(-1)).toEqual([{ filename: 'photo.jpg', align: 'center' }])
  })

  it('does not emit source edits when selecting another image', async () => {
    wrapper = mount(component, { props: { params: { filename: 'first.jpg', width: '50%' }, top: 20, left: 20 }, global: { plugins: [i18n], stubs: { Teleport: true } } })
    await wrapper.setProps({ params: { filename: 'next.jpg', width: '80%', align: 'center' } })
    expect(wrapper.emitted('update')).toBeUndefined()
  })
})

it('takes no input over the page while the page takes none', async () => {
  wrapper = mount(ImageEditPopover, { props: { params: { filename: 'photo.jpg' }, top: 20, left: 20 }, global: { plugins: [i18n] } })
  expect(document.querySelector('body > .fixed')!.hasAttribute('inert')).toBe(false)
  await wrapper.setProps({ inert: true })
  expect(document.querySelector('body > .fixed')!.hasAttribute('inert')).toBe(true)
})
