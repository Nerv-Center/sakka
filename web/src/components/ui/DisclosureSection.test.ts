import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import DisclosureSection from './DisclosureSection.vue'

describe('DisclosureSection accessibility', () => {
  it('announces expansion and links the trigger to its content', async () => {
    const first = mount(DisclosureSection, {props:{title:'robots.txt',open:false},slots:{default:'Generated directives'}})
    const button = first.get('button')
    expect(button.attributes('aria-expanded')).toBe('false')
    await button.trigger('click')
    expect(first.emitted('update:open')).toEqual([[true]])
    await first.setProps({open:true})
    expect(button.attributes('aria-expanded')).toBe('true')
    const contentId = button.attributes('aria-controls')!
    expect(first.get(`[id="${contentId}"]`).text()).toBe('Generated directives')
    expect(contentId).toBeTruthy()
    first.unmount()
  })
})
