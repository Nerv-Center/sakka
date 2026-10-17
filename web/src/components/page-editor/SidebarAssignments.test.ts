import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import SidebarAssignments from './SidebarAssignments.vue'
import en from '@/i18n/locales/en.json'

describe('sidebar assignments', () => {
  it('lets the editor remove a retained target that is no longer available', async () => {
    const wrapper = mount(SidebarAssignments, {
      props: { modelValue: [{ kind: 'space', slug: 'removed-space' }], choices: [] },
      global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
    })
    expect(wrapper.text()).toContain('removed-space')
    const checkbox = wrapper.get('input[type="checkbox"]')
    expect((checkbox.element as HTMLInputElement).checked).toBe(true)
    await checkbox.setValue(false)
    expect(wrapper.emitted('update:modelValue')!.at(-1)).toEqual([[]])
  })
})
