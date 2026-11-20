import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import ApplyingEditsStatus from './ApplyingEditsStatus.vue'

const wrappers: VueWrapper[] = []
beforeEach(() => { vi.useFakeTimers() })
afterEach(() => { wrappers.splice(0).forEach(wrapper => wrapper.unmount()); vi.useRealTimers() })
function mountStatus(held: boolean) {
  const wrapper = mount(ApplyingEditsStatus, { props: { held }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  wrappers.push(wrapper)
  return wrapper
}

it('shows nothing for the first 500 ms of a wait', async () => {
  const wrapper = mountStatus(true)
  await vi.advanceTimersByTimeAsync(499)
  expect(wrapper.find('[role="status"]').exists()).toBe(false)
})
it('shows Applying edits from 500 ms and turns slow from 3 s', async () => {
  const wrapper = mountStatus(true)
  await vi.advanceTimersByTimeAsync(500)
  expect(wrapper.get('[role="status"]').text()).toBe('Applying edits')
  expect(wrapper.get('.spinner').classes()).not.toContain('slow')
  await vi.advanceTimersByTimeAsync(2500)
  expect(wrapper.get('.spinner').classes()).toContain('slow')
})
it('goes once no input is held, and starts over for the next wait', async () => {
  const wrapper = mountStatus(true)
  await vi.advanceTimersByTimeAsync(3000)
  await wrapper.setProps({ held: false })
  expect(wrapper.find('[role="status"]').exists()).toBe(false)
  await vi.advanceTimersByTimeAsync(5000)
  expect(wrapper.find('[role="status"]').exists()).toBe(false)
  await wrapper.setProps({ held: true })
  await vi.advanceTimersByTimeAsync(500)
  expect(wrapper.get('.spinner').classes()).not.toContain('slow')
})
it('shows nothing while no input is held', async () => {
  const wrapper = mountStatus(false)
  await vi.advanceTimersByTimeAsync(5000)
  expect(wrapper.find('[role="status"]').exists()).toBe(false)
})
