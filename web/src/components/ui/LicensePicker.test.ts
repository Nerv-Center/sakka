import { expect, it } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import LicensePicker from './LicensePicker.vue'

const global = { plugins: [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })] }

it('shows a licence outside the list as the chosen value', async () => {
  const wrapper = mount(LicensePicker, { props: { modelValue: 'My own terms', placeholder: 'Site default (CC BY 4.0)' }, global, attachTo: document.body })
  expect(wrapper.get('.select-trigger').text()).toBe('My own terms')
  await wrapper.get('.select-trigger').trigger('click'); await flushPromises()
  const options = wrapper.findAll('[role="option"]').map(option => option.text())
  expect(options[0]).toContain('Site default (CC BY 4.0)')
  expect(options[1]).toBe('My own terms')
  expect(options.filter(option => option === 'My own terms')).toHaveLength(1)
  wrapper.unmount()
})

it('keeps the custom licence field for a licence outside the presets', () => {
  const wrapper = mount(LicensePicker, { props: { modelValue: 'My own terms', size: 'medium' }, global })
  expect((wrapper.get('input[type="text"]:not([role="combobox"])').element as HTMLInputElement).value).toBe('My own terms')
})

it('offers no clear button when it is not clearable', () => {
  const clearable = mount(LicensePicker, { props: { modelValue: 'CC-BY-4.0' }, global })
  expect(clearable.find('button[aria-label="Clear"]').exists()).toBe(true)
  const fixed = mount(LicensePicker, { props: { modelValue: 'CC-BY-4.0', clearable: false }, global })
  expect(fixed.find('button[aria-label="Clear"]').exists()).toBe(false)
})

it('names its trigger by the given label, then the chosen value', () => {
  const wrapper = mount(LicensePicker, { props: { modelValue: 'CC-BY-4.0', ariaLabelledby: 'licence-label' }, global })
  const trigger = wrapper.get('.select-trigger')
  expect(trigger.attributes('aria-label')).toBeUndefined()
  const [label, value] = trigger.attributes('aria-labelledby')!.split(' ')
  expect(label).toBe('licence-label')
  expect(wrapper.get(`[id="${value}"]`).text()).toBe('CC BY 4.0')
})
