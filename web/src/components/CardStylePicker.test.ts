import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { nextTick } from 'vue'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

vi.mock('@/api/client', () => ({
  getCardStyles: vi.fn().mockResolvedValue([
    { key: 'dominant', has_body: true },
    { key: 'glass', has_body: true },
    { key: 'minimal', has_body: false },
  ]),
  getComponentConfig: vi.fn().mockResolvedValue({
    values: { image_style: 'dominant' }, sources: {}, inherited: {},
  }),
  // useAdminTheme (imported for preview mode) writes prefs through on change —
  // no-op them so its debounce can't throw in tests.
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
  updateUserPreferences: vi.fn().mockResolvedValue({}),
}))

import { getCardStyles, getComponentConfig, type ComponentConfigState } from '@/api/client'
import CardStylePicker from './CardStylePicker.vue'
import { useAdminTheme } from '@/composables/useAdminTheme'

// EditorDialog teleports to body; render it inline so wrapper.find sees it.
const mountOpts = { global: { stubs: { Teleport: true } } }

function mountPicker(modelValue = '') {
  return mount(CardStylePicker, { props: { modelValue, theme: 'vanilla-base' }, ...mountOpts })
}

describe('CardStylePicker trigger', () => {
  it('shows the effective selection: theme default when no override', async () => {
    const w = mountPicker('')
    await flushPromises()
    const trigger = w.find('[data-testid="card-style-trigger"]')
    expect(trigger.exists()).toBe(true)
    expect(trigger.text()).toContain('dominant')
    expect(trigger.text()).toContain('Theme default')
  })

  it('shows the override name and the Override hint when overridden', async () => {
    const w = mountPicker('glass')
    await flushPromises()
    const trigger = w.find('[data-testid="card-style-trigger"]')
    expect(trigger.text()).toContain('glass')
    expect(trigger.text()).toContain('Override')
  })
})

describe('CardStylePicker modal', () => {
  it('opens on trigger click with one row per catalog style, default badged + selected checked', async () => {
    const w = mountPicker('')
    await flushPromises()
    expect(w.find('[data-testid="card-style-modal"]').exists()).toBe(false)
    await w.find('[data-testid="card-style-trigger"]').trigger('click')

    expect(w.find('[data-testid="card-style-modal"]').exists()).toBe(true)
    expect(w.findAll('.csp-item')).toHaveLength(3)
    const dominant = w.find('.csp-item[data-style="dominant"]')
    expect(dominant.find('.csp-badge').exists()).toBe(true)
    expect(dominant.classes()).toContain('is-selected')
  })

  it('picking a non-default style emits it; picking the default clears the override', async () => {
    const w = mountPicker('')
    await flushPromises()
    await w.find('[data-testid="card-style-trigger"]').trigger('click')

    await w.find('.csp-item[data-style="glass"]').trigger('click')
    expect(w.emitted('update:modelValue')?.[0]).toEqual(['glass'])

    // Picking the theme default means "inherit" → emits ''.
    await w.find('.csp-item[data-style="dominant"]').trigger('click')
    expect(w.emitted('update:modelValue')?.[1]).toEqual([''])
  })

  it('shows a reset only when overridden, and reset emits empty', async () => {
    const w = mountPicker('glass')
    await flushPromises()
    await w.find('[data-testid="card-style-trigger"]').trigger('click')

    const reset = w.find('[data-testid="card-style-reset"]')
    expect(reset.exists()).toBe(true)
    expect(w.find('.csp-item[data-style="glass"]').classes()).toContain('is-selected')

    await reset.trigger('click')
    expect(w.emitted('update:modelValue')?.[0]).toEqual([''])
  })
})

describe('CardStylePicker stage', () => {
  it('mounts one preloaded stage frame per style; picking switches visibility without recreating them', async () => {
    // Regression: the stage used to carry :key="selected" — every pick destroyed
    // the iframe and refetched the preview (~100ms+ per click on a debug
    // backend). All frames now mount once per open; picking flips visibility.
    const w = mountPicker('')
    await flushPromises()
    await w.find('[data-testid="card-style-trigger"]').trigger('click')

    const frames = w.findAll('iframe.csp-stage-frame')
    expect(frames).toHaveLength(3)
    const srcsBefore = frames.map(f => f.attributes('src'))
    expect(w.find('.csp-shell.is-active iframe').attributes('data-style-key')).toBe('dominant')

    await w.find('.csp-item[data-style="glass"]').trigger('click')
    await w.setProps({ modelValue: 'glass' })

    const after = w.findAll('iframe.csp-stage-frame')
    expect(after).toHaveLength(3)
    expect(after.map(f => f.attributes('src'))).toEqual(srcsBefore)
    expect(w.find('.csp-shell.is-active iframe').attributes('data-style-key')).toBe('glass')
  })

  it('shows a loading indicator until the selected stage frame loads', async () => {
    const w = mountPicker('')
    await flushPromises()
    await w.find('[data-testid="card-style-trigger"]').trigger('click')
    expect(w.find('.csp-stage-loading').exists()).toBe(true)

    await w.find('iframe.csp-stage-frame[data-style-key="dominant"]').trigger('load')
    expect(w.find('.csp-stage-loading').exists()).toBe(false)
  })
})

describe('CardStylePicker previews follow admin light/dark', () => {
  beforeEach(() => { useAdminTheme().setMode('dark') })
  afterEach(() => { useAdminTheme().setMode('auto') })

  // happy-dom gives iframes a null contentDocument; install a real one we can
  // inspect — the component sets data-theme on iframe.contentDocument.documentElement.
  function stubFrameDoc(frame: HTMLIFrameElement): Document {
    const doc = document.implementation.createHTMLDocument('')
    Object.defineProperty(frame, 'contentDocument', { configurable: true, value: doc })
    return doc
  }

  it('seeds the trigger preview to the admin mode and neutralizes wrapper spacing', async () => {
    const w = mountPicker('')
    await flushPromises()
    const frame = w.find('iframe.csp-mini-frame')
    expect(frame.exists()).toBe(true)
    const doc = stubFrameDoc(frame.element as HTMLIFrameElement)
    await frame.trigger('load')
    expect(doc.documentElement.getAttribute('data-theme')).toBe('dark')
    // The preview page's body padding + grid margin are zeroed so the tile
    // shows only the card (the old gallery's overflow bug came from this).
    expect(doc.getElementById('csp-fit')).not.toBeNull()
    w.unmount()
  })

  it('re-seeds loaded previews when the admin flips light/dark', async () => {
    const w = mountPicker('')
    await flushPromises()
    const frame = w.find('iframe.csp-mini-frame')
    const doc = stubFrameDoc(frame.element as HTMLIFrameElement)
    await frame.trigger('load')
    expect(doc.documentElement.getAttribute('data-theme')).toBe('dark')

    useAdminTheme().setMode('light')
    await nextTick()
    expect(doc.documentElement.getAttribute('data-theme')).toBe('light')
    w.unmount()
  })
})

it('ignores a previous theme default that arrives after switching', async () => {
  let release!: (value: ComponentConfigState) => void
  vi.mocked(getComponentConfig).mockReturnValueOnce(new Promise(resolve => { release = resolve }))
  const w = mountPicker()
  try {
    await flushPromises()
    vi.mocked(getCardStyles).mockResolvedValueOnce([{ key: 'glass', has_body: true }, { key: 'minimal', has_body: false }])
    await w.setProps({ theme: 'ocean' })
    await flushPromises()
    release({ values: { image_style: 'minimal' }, sources: {}, inherited: {} })
    await flushPromises()
    expect(w.get('[data-testid="card-style-trigger"] iframe').attributes('src'))
      .toBe('/api/themes/ocean/card-styles/glass/preview')
  } finally {
    w.unmount()
  }
})

it('does not preview a previous theme’s style while the new catalog loads', async () => {
  const w = mountPicker('minimal')
  const frame = '[data-testid="card-style-trigger"] iframe'
  try {
    await flushPromises()
    expect(w.get(frame).attributes('src')).toContain('/minimal/preview')
    let release!: (styles: Awaited<ReturnType<typeof getCardStyles>>) => void
    vi.mocked(getCardStyles).mockReturnValueOnce(new Promise(resolve => { release = resolve }))
    await w.setProps({ theme: 'ocean' })
    const early = w.find(frame).exists()
    release([{ key: 'glass', has_body: true }])
    await flushPromises()
    expect(early).toBe(false)
    expect(w.get(frame).attributes('src')).toBe('/api/themes/ocean/card-styles/glass/preview')
  } finally {
    w.unmount()
  }
})

it.each(['', 'retired', 'minimal'])(
  'only requests a known preview key while resolving "%s"',
  async modelValue => {
    let resolveDefault!: (value: ComponentConfigState) => void
    const pending = new Promise<ComponentConfigState>(resolve => {
      resolveDefault = resolve
    })
    vi.mocked(getComponentConfig).mockClear().mockReturnValueOnce(pending)

    const w = mountPicker(modelValue)
    const frame = '[data-testid="card-style-trigger"] iframe'

    try {
      await flushPromises()
      expect(getComponentConfig).toHaveBeenCalledOnce()
      const earlySources = w.findAll(frame).map(f => f.attributes('src'))

      resolveDefault({
        values: { image_style: 'glass' },
        sources: {},
        inherited: {},
      })
      await flushPromises()

      const base = '/api/themes/vanilla-base/card-styles/'
      expect(earlySources).toEqual(modelValue === 'minimal' ? [base + 'minimal/preview'] : [])
      expect(w.get(frame).attributes('src')).toBe(
        base + (modelValue === 'minimal' ? 'minimal' : 'glass') + '/preview',
      )
    } finally {
      w.unmount()
    }
  },
)
