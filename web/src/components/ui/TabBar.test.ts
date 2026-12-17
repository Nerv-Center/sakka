import { afterEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createMemoryHistory, createRouter } from 'vue-router'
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

  it('follows modelValue for the active class', async () => {
    const w = mountBar('jobs')
    await flushPromises()
    const active = () => w.findAll('[role="tab"]').map(t => t.classes().includes('tab-btn-active'))
    expect(active()).toEqual([true, false, false])
    await w.setProps({ modelValue: 'history' })
    expect(active()).toEqual([false, false, true])
  })

  it('keeps the old tab selected when the parent ignores the change', async () => {
    const w = mountBar('jobs')
    await flushPromises()
    await w.findAll('[role="tab"]')[1]!.trigger('click')
    await flushPromises()
    const rendered = w.findAll('[role="tab"]')
    expect(w.emitted('update:modelValue')).toEqual([['presets']])
    expect(rendered.map(t => t.attributes('aria-selected'))).toEqual(['true', 'false', 'false'])
    expect(rendered.map(t => t.classes().includes('tab-btn-active'))).toEqual([true, false, false])
    await rendered[1]!.trigger('click')
    expect(w.emitted('update:modelValue')).toEqual([['presets'], ['presets']])
  })

  it('draws small tabs with size sm and leaves the default size alone', async () => {
    const small = mount(TabBar, { props: { modelValue: 'jobs', tabs, label: 'Sections', size: 'sm' as const }, attachTo: document.body })
    await flushPromises()
    expect(small.findAll('[role="tab"]').map(t => t.classes().includes('tab-btn-sm'))).toEqual([true, true, true])
    const normal = mountBar()
    await flushPromises()
    expect(normal.findAll('[role="tab"]').some(t => t.classes().includes('tab-btn-sm'))).toBe(false)
  })

  describe('with link tabs', () => {
    async function mountLinks() {
      const router = createRouter({ history: createMemoryHistory(), routes: ['/a', '/b'].map(path => ({ path, component: { template: '<div />' } })) })
      await router.push('/a')
      const linkTabs = [{ id: 'a', label: 'A', to: '/a' }, { id: 'b', label: 'B', to: '/b' }]
      const w = mount(TabBar, { props: { modelValue: 'a', tabs: linkTabs, label: 'Pages' }, attachTo: document.body, global: { plugins: [router] } })
      await flushPromises()
      return { w, router }
    }

    it('renders an anchor with the resolved href and the tab role', async () => {
      const { w } = await mountLinks()
      const rendered = w.findAll('[role="tab"]')
      expect(rendered.map(t => t.element.tagName)).toEqual(['A', 'A'])
      expect(rendered[1]!.attributes('href')).toBe('/b')
      expect(rendered[1]!.attributes('data-value')).toBe('b')
    })

    it('navigates once on a click and leaves navigation on keys to the parent', async () => {
      const { w, router } = await mountLinks()
      const push = vi.spyOn(router, 'push')
      await w.findAll('[role="tab"]')[1]!.trigger('click')
      await flushPromises()
      expect(router.currentRoute.value.path).toBe('/b')
      expect(push).toHaveBeenCalledTimes(1)
      expect(w.emitted('update:modelValue')).toBeUndefined()
      await w.findAll('[role="tab"]')[0]!.trigger('keydown', { key: 'ArrowRight' })
      expect(w.emitted('update:modelValue')).toEqual([['b']])
    })
  })
})
