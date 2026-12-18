import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { config, enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import base from '@/i18n/locales/en.json'
import tagLists from '@/i18n/locales/tag-lists.en.json'
import { fakeUsePopover, popoverCall } from '../../../test/fake-use-popover'
import ListIconPicker from './ListIconPicker.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en: { ...base, tagLists } } })]

const mood = vi.hoisted(() => ({ usePopover: vi.fn() }))
vi.mock('mood-web/vue', async importOriginal => ({ ...await importOriginal<typeof import('mood-web/vue')>(), ...mood }))

enableAutoUnmount(afterEach)
beforeEach(() => { mood.usePopover.mockReset().mockImplementation(fakeUsePopover()) })

async function openPicker(modelValue = 'catalog') {
  const wrapper = mount(ListIconPicker, { props: { modelValue }, attachTo: document.body })
  popoverCall(mood.usePopover).controller().open()
  await flushPromises()
  return wrapper
}

describe('ListIconPicker', () => {
  it('draws the current icon on its button and marks it in the grid', async () => {
    const wrapper = await openPicker('music')
    expect(wrapper.get('button[aria-label="List icon"] span').classes()).toContain('i-carbon-music')
    expect(wrapper.findAll('[aria-pressed="true"]').map(b => b.attributes('aria-label'))).toEqual(['Music'])
  })

  it('emits the chosen icon and closes the grid', async () => {
    const wrapper = await openPicker()
    await wrapper.get('button[aria-label="Camera"]').trigger('click')
    expect(wrapper.emitted('update:modelValue')).toEqual([['camera']])
    expect(popoverCall(mood.usePopover).controller().isOpen).toBe(false)
  })
})
