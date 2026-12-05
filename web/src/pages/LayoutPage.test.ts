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

import { getLayout, updateLayout, triggerBuild } from '@/api/client'
import LayoutPage from './LayoutPage.vue'

function makeState(maxWidth: number): LayoutState {
  const values = {
    max_width: maxWidth,
    sticky_nav: false,
    grid_min_width: 16,
    grid_max_columns: 0,
    post_follows_page: false,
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
      grid_max_columns: 'builtin',
      post_follows_page: 'builtin',
      post_width: 'builtin',
      toc: 'builtin',
      show_tags: 'builtin',
      show_date: 'builtin',
      show_author: 'builtin',
    },
    inherited: { ...values, max_width: 48 },
  }
}

// Renders the controls without the full editor chrome.
const UiEditorStub = defineComponent({
  name: 'UiEditor',
  template: '<div><slot name="config" /><slot name="bottom-panel" /></div>',
})

async function mountWithMaxWidth(maxWidth: number, overridden = false): Promise<VueWrapper> {
  const state = makeState(maxWidth)
  if (overridden) state.sources.max_width = 'instance'
  vi.mocked(getLayout).mockResolvedValue(state)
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
  return wrapper
}

describe('LayoutPage independent width ceilings', () => {
  beforeEach(() => vi.clearAllMocks())

  it('keeps the reading setting when a narrower page constrains its visible width', async () => {
    const wrapper = await mountWithMaxWidth(24)
    const slider = wrapper.get('input[type="range"][aria-label="Content width"]')
    expect(slider.attributes('max')).toBe('120')
    expect((slider.element as HTMLInputElement).value).toBe('42')
    expect(wrapper.text()).toContain('Limited by page width')
    expect(wrapper.findAll('.width-control')).toHaveLength(3)
    wrapper.unmount()
  })

  it('does not show a page constraint when there is room for the reading ceiling', async () => {
    const wrapper = await mountWithMaxWidth(120)
    const slider = wrapper.get('input[type="range"][aria-label="Content width"]')
    expect(slider.attributes('max')).toBe('120')
    expect(wrapper.text()).not.toContain('Limited by page width')
    wrapper.unmount()
  })

  it('resetting one width leaves another invalid draft intact', async () => {
    const wrapper = await mountWithMaxWidth(48, true)
    const page = wrapper.get('input[type="number"][aria-label="Page width"]')
    const reading = wrapper.get('input[type="number"][aria-label="Content width"]')
    await page.setValue('19')
    await reading.setValue('18')
    await wrapper.get('.width-control .src-reset').trigger('click')
    await flushPromises()
    const remaining = wrapper.get('input[type="number"][aria-label="Content width"]')
    expect((remaining.element as HTMLInputElement).value).toBe('18')
    expect(remaining.attributes('aria-invalid')).toBe('true')
    const reset = wrapper.get('input[type="number"][aria-label="Page width"]')
    expect((reset.element as HTMLInputElement).value).toBe('48')
    expect(reset.attributes('aria-invalid')).toBeUndefined()
    wrapper.unmount()
  })

})

describe('LayoutPage publishing', () => {
  beforeEach(() => vi.clearAllMocks())

  async function mountEditor(): Promise<VueWrapper> {
    vi.mocked(getLayout).mockResolvedValue(makeState(48))
    vi.mocked(updateLayout).mockResolvedValue(makeState(60))
    vi.mocked(triggerBuild).mockResolvedValue(undefined as never)
    const wrapper = mount(LayoutPage, {
      global: { stubs: { FixturePreview: defineComponent({ name: 'FixturePreview', setup: (_, { expose }) => { expose({ renderPreview: () => {}, previewRef: null }); return () => null } }), EditorToolbarNav: true, CssUnitInput: true } },
    })
    await flushPromises()
    return wrapper
  }
  const status = (w: VueWrapper) => w.get('[data-testid="publish-state"]').text()
  const button = (w: VueWrapper, text: string) => w.findAll('button').find(b => b.text() === text)
  const edit = (w: VueWrapper) => w.get('input[type="number"][aria-label="Page width"]').setValue('60')

  it('has no Refresh or Save button, only Publish', async () => {
    const wrapper = await mountEditor()
    expect(button(wrapper, 'Refresh')).toBeUndefined()
    expect(button(wrapper, 'Save')).toBeUndefined()
    expect(button(wrapper, 'Publish')).toBeDefined()
    expect(status(wrapper)).toBe('Published')
    wrapper.unmount()
  })

  it('shows Unpublished changes after an edit and Published after Publish', async () => {
    const wrapper = await mountEditor()
    await edit(wrapper)
    expect(status(wrapper)).toBe('Unpublished changes')
    await button(wrapper, 'Publish')!.trigger('click')
    await flushPromises()
    expect(updateLayout).toHaveBeenCalledTimes(1)
    expect(triggerBuild).toHaveBeenCalledTimes(1)
    expect(status(wrapper)).toBe('Published')
    wrapper.unmount()
  })

  it('lets a failed build be published again', async () => {
    const wrapper = await mountEditor()
    vi.mocked(triggerBuild).mockRejectedValueOnce(new Error('Build failed'))
    await edit(wrapper)
    await button(wrapper, 'Publish')!.trigger('click')
    await flushPromises()
    expect(status(wrapper)).toBe('Publish failed. The previous version is still live.')
    expect(button(wrapper, 'Publish')!.attributes('disabled')).toBeUndefined()

    await button(wrapper, 'Publish')!.trigger('click')
    await flushPromises()
    expect(triggerBuild).toHaveBeenCalledTimes(2)
    expect(updateLayout).toHaveBeenCalledTimes(1)
    expect(status(wrapper)).toBe('Published')
    wrapper.unmount()
  })

  it('shows the publish failure when the build fails', async () => {
    const wrapper = await mountEditor()
    vi.mocked(triggerBuild).mockRejectedValueOnce(new Error('Build failed'))
    await edit(wrapper)
    await button(wrapper, 'Publish')!.trigger('click')
    await flushPromises()
    expect(status(wrapper)).toBe('Publish failed. The previous version is still live.')
    wrapper.unmount()
  })
})
