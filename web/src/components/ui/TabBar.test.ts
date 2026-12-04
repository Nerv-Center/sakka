import { afterEach, describe, expect, it } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import TabBar from './TabBar.vue'

enableAutoUnmount(afterEach)

const tabs = [
  { id: 'jobs', label: 'Jobs', count: 3 },
  { id: 'presets', label: 'Presets' },
  { id: 'history', label: 'History', count: 0 },
]

function mountBar(modelValue = 'jobs') {
  return mount(TabBar, { props: { modelValue, tabs, label: 'Sections' }, attachTo: document.body })
}

describe('TabBar', () => {
  it('renders one tab per entry with its label and count', async () => {
    const w = mountBar()
    await flushPromises()
    const rendered = w.findAll('[role="tab"]')
    expect(rendered).toHaveLength(3)
    expect(rendered[0]!.text()).toBe('Jobs 3')
    expect(rendered[1]!.text()).toBe('Presets')
    expect(rendered[2]!.text()).toBe('History 0')
    expect(w.get('[role="tablist"]').attributes('aria-label')).toBe('Sections')
  })

  it('emits update:modelValue with the id of the clicked tab', async () => {
    const w = mountBar()
    await flushPromises()
    await w.findAll('[role="tab"]')[1]!.trigger('click')
    expect(w.emitted('update:modelValue')).toEqual([['presets']])
  })

  it('wraps from the last tab to the first on ArrowRight', async () => {
    const w = mountBar('history')
    await flushPromises()
    const rendered = w.findAll('[role="tab"]')
    ;(rendered[2]!.element as HTMLElement).focus()
    await rendered[2]!.trigger('keydown', { key: 'ArrowRight' })
    await flushPromises()
    expect(w.emitted('update:modelValue')).toEqual([['jobs']])
    expect(document.activeElement).toBe(rendered[0]!.element)
  })

  it('puts only the active tab in the tab order and follows an outside change', async () => {
    const w = mountBar('jobs')
    await flushPromises()
    const index = () => w.findAll('[role="tab"]').map(t => t.attributes('tabindex'))
    expect(index()).toEqual(['0', '-1', '-1'])
    await w.setProps({ modelValue: 'presets' })
    await flushPromises()
    expect(index()).toEqual(['-1', '0', '-1'])
    expect(w.findAll('[role="tab"]').map(t => t.attributes('aria-selected'))).toEqual(['false', 'true', 'false'])
    expect(w.emitted('update:modelValue')).toBeUndefined()
  })
})
