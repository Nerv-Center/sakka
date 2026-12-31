import { mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'
import { createI18n } from 'vue-i18n'
import ListPagination from './ListPagination.vue'

function render(props: { page: number; total: number; pageSize: number; label?: string; busy?: boolean; busyLabel?: string }) {
  return mount(ListPagination, {
    props,
    global: { plugins: [createI18n({ legacy: false, locale: 'en' })] },
  })
}

describe('ListPagination', () => {
  it('groups digits in the range and the page count', () => {
    const wrapper = render({ page: 1_003, total: 60_109, pageSize: 50, label: 'log entries' })
    expect(wrapper.text()).toContain('50,101–50,150 of 60,109 log entries')
    expect(wrapper.text()).toContain('Page 1,003 of 1,203')
  })

  it('shows a spinner and a status message and disables both buttons while busy', () => {
    const wrapper = render({ page: 3, total: 3218, pageSize: 50, busy: true, busyLabel: 'Loading page 4' })
    expect(wrapper.findAll('[role="status"]').map(status => status.text())).toContain('Loading page 4')
    expect(wrapper.text()).not.toContain('Page 3 of 65')
    expect(wrapper.get('.animate-spin').attributes('aria-hidden')).toBe('true')
    expect(wrapper.findAll('button').every(button => button.element.disabled)).toBe(true)
  })

  it('emits the adjacent pages', async () => {
    const wrapper = render({ page: 3, total: 3218, pageSize: 50 })
    const [previous, next] = wrapper.findAll('button')
    await next!.trigger('click')
    await previous!.trigger('click')
    expect(wrapper.emitted('update:page')).toEqual([[4], [2]])
  })
})
