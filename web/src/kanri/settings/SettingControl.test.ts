import { describe, it, expect } from 'vitest'
import { mount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SettingControl from './SettingControl.vue'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]
import type { SettingDescriptor } from './settings-registry'

const textDesc: SettingDescriptor = {
  key: 'description', label: 'Description', group: 'Identity',
  scope: 'space', kind: 'scalar', control: 'text', spaceField: 'description',
}
const selectDesc: SettingDescriptor = {
  key: 'space_type', label: 'Type', group: 'Identity',
  scope: 'space', kind: 'scalar', control: 'select', spaceField: 'space_type',
  options: [{ name: 'Blog', slug: 'blog' }, { name: 'Wiki', slug: 'wiki' }],
}
const toggleDesc: SettingDescriptor = {
  key: 'flag', label: 'Flag', group: 'X',
  scope: 'instance', kind: 'scalar', control: 'toggle', instanceField: 'flag',
}

describe('SettingControl', () => {
  it('renders a text input and emits update on input', async () => {
    const w = mount(SettingControl, {
      props: { descriptor: textDesc, modelValue: 'hi' },
    })
    const input = w.get('input[type="text"]')
    expect((input.element as HTMLInputElement).value).toBe('hi')
    await input.setValue('bye')
    expect(w.emitted('update:modelValue')!.at(-1)).toEqual(['bye'])
  })

  it('renders a native select for the select control', () => {
    const w = mount(SettingControl, {
      props: { descriptor: selectDesc, modelValue: 'blog' },
    })
    expect(w.findAll('option').map(o => o.attributes('value'))).toEqual(['blog', 'wiki'])
  })

  it('renders a ToggleSwitch for the toggle control and emits boolean→string', async () => {
    const w = mount(SettingControl, {
      props: { descriptor: toggleDesc, modelValue: 'false' },
      global: { stubs: { ToggleSwitch: { template: '<button @click="$emit(\'update:modelValue\', true)" />' } } },
    })
    await w.get('button').trigger('click')
    expect(w.emitted('update:modelValue')!.at(-1)).toEqual(['true'])
  })
})
