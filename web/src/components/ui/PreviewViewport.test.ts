import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { nextTick } from 'vue'
import en from '@/i18n/locales/en.json'
import PreviewViewport from './PreviewViewport.vue'

let wrapper: VueWrapper | undefined
let resized: ResizeObserverCallback
beforeEach(() => {
  vi.stubGlobal('ResizeObserver', class {
    constructor(callback: ResizeObserverCallback) { resized = callback }
    observe() {}
    disconnect() {}
  })
})

async function resize(width: number, height: number) {
  resized([{ contentRect: new DOMRect(0, 0, width, height) } as ResizeObserverEntry], {} as ResizeObserver)
  await nextTick()
}

afterEach(() => {
  wrapper?.unmount()
  vi.unstubAllGlobals()
})

it('preserves a custom width draft through a resize before blur commits it', async () => {
  wrapper = mount(PreviewViewport, { props: { enabled: true }, global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
  } })
  await resize(900, 600)
  await wrapper.findAll('.viewport-presets')[0]!.findAll('button')[3]!.trigger('click')
  await wrapper.findAll('.viewport-details button')[1]!.trigger('click')
  const input = wrapper.get<HTMLInputElement>('input')
  await input.trigger('focus')
  input.element.value = '430'
  await input.trigger('input')
  await resize(470, 560)
  expect(input.element.value).toBe('430')
  expect(wrapper.get('.viewport-stage').attributes('style')).toContain('width: 1280px')
  await input.trigger('change')
  expect(input.element.value).toBe('430')
  expect(wrapper.get('.viewport-stage').attributes('style')).toContain('width: 430px')
})

it.each([['', '1280'], ['100', '240'], ['4000', '3840']])('normalizes width draft %s on commit to %s', async (draft, expected) => {
  wrapper = mount(PreviewViewport, { props: { enabled: true }, global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
  } })
  await resize(900, 600)
  await wrapper.findAll('.viewport-presets')[0]!.findAll('button')[3]!.trigger('click')
  const input = wrapper.get<HTMLInputElement>('input')
  input.element.value = draft
  await input.trigger('input')
  await resize(470, 560)
  expect(input.element.value).toBe(draft)
  await input.trigger('change')
  expect(input.element.value).toBe(expected)
  expect(wrapper.get('.viewport-stage').attributes('style')).toContain(`width: ${expected}px`)
})
