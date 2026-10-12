import { afterEach, describe, expect, it } from 'vitest'
import { defineComponent, ref } from 'vue'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'
import { createMemoryHistory, createRouter } from 'vue-router'
import { useSettingAnchor } from './useSettingAnchor'

enableAutoUnmount(afterEach)

describe('setting search anchors', () => {
  it.each([
    '<div ref="root" data-setting-id="sections">Portal sections</div>',
    '<div ref="root"><div data-setting-id="sections">Portal sections</div></div>',
  ])('highlights a matching root or nested setting', async (template) => {
    const component = defineComponent({
      setup() { const root = ref<HTMLElement | null>(null); useSettingAnchor(root); return { root } },
      template,
    })
    const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/portal', component }] })
    await router.push('/portal#sections')
    const wrapper = mount(component, { global: { plugins: [router] } })
    await flushPromises()
    expect(wrapper.get('[data-setting-id="sections"]').classes()).toContain('setting-highlight')
  })
})
