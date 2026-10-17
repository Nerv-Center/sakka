import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import SlideDetails from './SlideDetails.vue'

describe('editable slide details', () => {
  it('edits, reorders and removes details without losing the paired value', async () => {
    const details = [{ label: 'Species', value: 'Human' }, { label: 'Ability', value: 'Flight' }]
    const wrapper = mount(SlideDetails, { props: { details }, global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
    await wrapper.findAll('textarea')[1]!.setValue('Capable of flight')
    expect(wrapper.emitted('update')!.at(-1)![0]).toEqual([details[0], { label: 'Ability', value: 'Capable of flight' }])
    await wrapper.findAll('[aria-label="Move up"]')[1]!.trigger('click')
    expect(wrapper.emitted('update')!.at(-1)![0]).toEqual([details[1], details[0]])
    await wrapper.findAll('[aria-label="Remove"]')[0]!.trigger('click')
    expect(wrapper.emitted('update')!.at(-1)![0]).toEqual([details[1]])
    expect(details[1]!.value).toBe('Flight')
    wrapper.unmount()
  })
})
