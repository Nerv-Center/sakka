import { expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import SegmentedControl from './SegmentedControl.vue'

it('draws an option with an icon as the icon, named by its label', async () => {
  const wrapper = mount(SegmentedControl, { props: { modelValue: 'left', options: [
    { value: 'left', label: 'Left', icon: 'i-carbon-text-align-left' }, { value: 'plain', label: 'Plain' }] } })
  const [iconButton, textButton] = wrapper.findAll('button')
  expect(iconButton!.attributes('title')).toBe('Left')
  expect(iconButton!.attributes('aria-label')).toBe('Left')
  expect(iconButton!.text()).toBe('')
  expect(iconButton!.get('span.i-carbon-text-align-left').attributes('aria-hidden')).toBe('true')
  expect(textButton!.text()).toBe('Plain')
  expect(textButton!.attributes('title')).toBeUndefined()
  expect(textButton!.attributes('aria-label')).toBeUndefined()
  await iconButton!.trigger('click')
  expect(wrapper.emitted('update:modelValue')).toEqual([['left']])
})
