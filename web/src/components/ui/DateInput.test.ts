import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import DateInput from './DateInput.vue'

const time = '2026-10-27T09:00'

/** The field of a stored time, with `incomplete` as what the browser says about its parts. */
function open(incomplete: boolean) {
  const wrapper = mount(DateInput, {
    props: { modelValue: time, time: true, 'onUpdate:modelValue': (value: string) => wrapper.setProps({ modelValue: value }) },
  })
  const input = wrapper.get<HTMLInputElement>('input')
  Object.defineProperty(input.element, 'validity', { value: { badInput: incomplete } })
  return { wrapper, input }
}

describe('DateInput with a time', () => {
  // A browser sends no input event when the last parts of an incomplete time are cleared.
  it('drops the time when the field is left empty', async () => {
    const { wrapper, input } = open(false)
    input.element.value = ''
    await input.trigger('blur')
    expect(wrapper.emitted('update:modelValue')).toEqual([['']])
  })

  it('shows the kept time again when the field is left incomplete', async () => {
    const { wrapper, input } = open(true)
    await input.setValue('')
    await input.trigger('blur')
    expect(wrapper.emitted('update:modelValue')).toBeUndefined()
    expect(input.element.value).toBe(time)
  })

  it('says nothing when the field is left as it was', async () => {
    const { wrapper, input } = open(false)
    await input.trigger('blur')
    await wrapper.setProps({ modelValue: '' })
    await input.trigger('blur')
    expect(wrapper.emitted('update:modelValue')).toBeUndefined()
  })
})
