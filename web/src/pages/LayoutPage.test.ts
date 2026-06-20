import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises, config, type VueWrapper } from '@vue/test-utils'
import { defineComponent } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import type { LayoutState } from '@/api/client'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  getLayout: vi.fn(),
  updateLayout: vi.fn(),
  triggerBuild: vi.fn(),
}))

import { getLayout } from '@/api/client'
import LayoutPage from './LayoutPage.vue'

function makeState(maxWidth: number): LayoutState {
  const values = {
    max_width: maxWidth,
    sticky_nav: false,
    grid_min_width: 16,
    post_width: 42,
    toc: 'floating',
    show_tags: true,
    show_date: true,
    show_author: true,
  }
  return {
    values,
    sources: {
      max_width: 'builtin',
      sticky_nav: 'builtin',
      grid_min_width: 'builtin',
      post_width: 'builtin',
      toc: 'builtin',
      show_tags: 'builtin',
      show_date: 'builtin',
      show_author: 'builtin',
    },
    inherited: { ...values, max_width: 48 },
  }
}

// Renders the page slots without the full editor chrome; forwards the
// activeGroup v-model so tests can switch to the Posts tab.
const UiEditorStub = defineComponent({
  name: 'UiEditor',
  template: '<div><slot name="config" /><slot name="bottom-panel" /></div>',
})

async function mountWithMaxWidth(maxWidth: number): Promise<VueWrapper> {
  vi.mocked(getLayout).mockResolvedValue(makeState(maxWidth))
  const wrapper = mount(LayoutPage, {
    global: {
      stubs: {
        UiEditor: UiEditorStub,
        FixturePreview: true,
        EditorToolbarNav: true,
        CssUnitInput: true,
      },
    },
  })
  await flushPromises()
  // Reading Width lives in the Posts tab.
  wrapper.findComponent({ name: 'UiEditor' }).vm.$emit('update:activeGroup', 'posts')
  await flushPromises()
  return wrapper
}

describe('LayoutPage reading-width cap', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('caps the Reading Width slider at the Content Max Width value', async () => {
    const wrapper = await mountWithMaxWidth(48)
    const slider = wrapper.find('input[type="range"]')
    expect(slider.exists()).toBe(true)
    // Regression: the slider used a fixed :max="80", offering 32rem of
    // dead range that the content container made geometrically unreachable.
    expect(slider.attributes('max')).toBe('48')
    expect(wrapper.find('.field-hint').text()).toContain('Capped by Content Max Width (48rem)')
  })

  it('falls back to the API ceiling (80) when Content Max Width exceeds it', async () => {
    const wrapper = await mountWithMaxWidth(120)
    const slider = wrapper.find('input[type="range"]')
    expect(slider.attributes('max')).toBe('80')
    // The content container is no longer the binding constraint — no cap hint.
    expect(wrapper.find('.field-hint').exists()).toBe(false)
  })
})