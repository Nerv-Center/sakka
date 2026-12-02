import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { mount, flushPromises, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
import { STORAGE_KEYS } from '@/utils/storage-keys'

// useEditorPrefs reads this on mount (load()) and on every setter call (set()).
vi.mock('@/api/client', () => ({
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
  patchUserSettings: vi.fn().mockResolvedValue({ values: {}, restart_required: [] }),
}))

// Opening, light dismiss, Escape and placement are mood-web's usePopover,
// tested there in real browsers; these tests check what the popover hands it.
const usePopover = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ usePopover }))

import QuickSettingsPopover from './QuickSettingsPopover.vue'
import { getUserPreferences, patchUserSettings } from '@/api/client'
import { fakeUsePopover, popoverCall } from '../../../test/fake-use-popover'

const patchMock = vi.mocked(patchUserSettings)

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

function makeLocalStorageMock(): Storage {
  const store = new Map<string, string>()
  return {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => { store.set(key, String(value)) },
    removeItem: (key: string) => { store.delete(key) },
    clear: () => { store.clear() },
    get length() { return store.size },
    key: (index: number) => [...store.keys()][index] ?? null,
  }
}

// RouterLink is stubbed the same way CardStyleLibrary.test.ts does, so `to`
// falls through as a plain attribute on the rendered <a> without needing a
// real router.
async function mountPopover(props: Record<string, unknown> = {}) {
  const w = mount(QuickSettingsPopover, {
    props: { top: 40, left: 60, ...props },
    attachTo: document.body,
    global: { stubs: { RouterLink: { template: '<a><slot/></a>' } } },
  })
  await flushPromises()
  return w
}

beforeEach(() => {
  usePopover.mockReset()
  usePopover.mockImplementation(fakeUsePopover())
  vi.useFakeTimers()
  vi.stubGlobal('localStorage', makeLocalStorageMock())
  vi.mocked(getUserPreferences).mockReset().mockResolvedValue({ preferences: {} })
  patchMock.mockReset().mockResolvedValue({ values: {}, restart_required: [] })
})

afterEach(async () => {
  await vi.runOnlyPendingTimersAsync()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('QuickSettingsPopover', () => {
  it('renders the six controls from composable state', async () => {
    const w = await mountPopover()

    expect(w.text()).toContain('Preview layout')
    expect(w.text()).toContain('Split ratio')
    // The font-size row label is "Font size" ("Editor font size" is only the
    // settings-search catalog label, not the rendered row).
    expect(w.text()).toContain('Font size')
    expect(w.text()).toContain('Word wrap')
    expect(w.text()).toContain('Vim mode')
    expect(w.text()).toContain('Autosave')

    // Preview layout + Autosave are SegmentedControls (radiogroup).
    expect(w.findAll('[role="radiogroup"]')).toHaveLength(2)
    // Word wrap + Vim mode are ToggleSwitches (switch).
    expect(w.findAll('[role="switch"]')).toHaveLength(2)
    // Split ratio is a RangeSlider; Font size is a NumberStepper.
    expect(w.find('input[type="range"]').exists()).toBe(true)
    expect(w.find('[data-testid="stepper-value"]').exists()).toBe(true)
  })

  it('calls getUserPreferences on mount (useEditorPrefs load())', async () => {
    await mountPopover()
    expect(vi.mocked(getUserPreferences)).toHaveBeenCalled()
  })

  it('links to /settings/editor for the rest of the settings', async () => {
    const w = await mountPopover()
    const link = w.find('a')
    expect(link.exists()).toBe(true)
    expect(link.attributes('to')).toBe('/settings/editor')
    expect(link.text()).toContain('All editor settings')
  })

  it('the word-wrap and vim-mode switches carry an aria-label (no adjacent <label> to name them otherwise)', async () => {
    const w = await mountPopover()
    expect(w.findAll('[role="switch"]')[0]!.attributes('aria-label')).toBe('Word wrap')
    expect(w.findAll('[role="switch"]')[1]!.attributes('aria-label')).toBe('Vim mode')
  })

  it('toggling word wrap fires setWordWrap and updates the switch + localStorage', async () => {
    const w = await mountPopover()
    expect(w.findAll('[role="switch"]')[0]!.attributes('aria-checked')).toBe('false')

    await w.findAll('[role="switch"]')[0]!.trigger('click')

    expect(w.findAll('[role="switch"]')[0]!.attributes('aria-checked')).toBe('true')
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_WORDWRAP)).toBe('1')
  })

  it('the font-size stepper fires setFontSize and updates the value + localStorage', async () => {
    const w = await mountPopover()
    expect((w.find('[data-testid="stepper-value"]').element as HTMLInputElement).value).toBe('13')

    await w.find('[data-testid="stepper-inc"]').trigger('click')

    expect((w.find('[data-testid="stepper-value"]').element as HTMLInputElement).value).toBe('14')
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_FONTSIZE)).toBe('14')
  })

  it('previews split ratio input and persists only on terminal change', async () => {
    const w = await mountPopover()
    const slider = w.get('input[type="range"]')
    ;(slider.element as HTMLInputElement).value = '60'
    await slider.trigger('input')
    await vi.advanceTimersByTimeAsync(500)
    expect(patchMock).not.toHaveBeenCalled()
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_SPLIT)).toBe('60')

    await w.get('input[type="range"]').trigger('change')
    await vi.advanceTimersByTimeAsync(500)
    expect(patchMock).toHaveBeenCalledWith({ 'split-ratio': '60' })
  })

  it('rolls back and surfaces a real quick-setting save failure', async () => {
    const log = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const failure = new Error('offline')
    try {
      patchMock.mockRejectedValueOnce(failure)
      const w = await mountPopover()
      await w.findAll('[role="switch"]')[0]!.trigger('click')
      await vi.advanceTimersByTimeAsync(500)
      await flushPromises()

      expect(w.get('[role="alert"]').text()).toContain('offline')
      expect(w.findAll('[role="switch"]')[0]!.attributes('aria-checked')).toBe('false')
      expect(localStorage.getItem(STORAGE_KEYS.EDITOR_WORDWRAP)).toBeNull()
      expect(log.mock.calls).toEqual([["Failed to save preference:", failure]])
    } finally {
      log.mockRestore()
    }
  })

  it('consumes expected supersession during rapid discrete edits', async () => {
    const w = await mountPopover()
    await w.get('[data-testid="stepper-inc"]').trigger('click')
    await w.get('[data-testid="stepper-inc"]').trigger('click')
    await vi.advanceTimersByTimeAsync(500)
    await flushPromises()

    expect(patchMock).toHaveBeenCalledWith({ 'font-size': '15' })
    expect(w.find('[role="alert"]').exists()).toBe(false)
  })

  it('switching preview layout fires setPreviewLayout and persists to localStorage', async () => {
    const w = await mountPopover()
    const tabOption = w.findAll('[role="radio"]').find(b => b.text() === 'Tab')!

    await tabOption.trigger('click')

    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT)).toBe('tab')
  })

  it('opens on mount at its anchor point, focusing the first control', async () => {
    await mountPopover({ top: 40, left: 60 })
    const call = popoverCall(usePopover)
    expect(call.trigger.value).toBeNull()
    expect(call.panel.value?.dataset.testid).toBe('quick-settings-popover')
    expect(call.options()).toMatchObject({ initialFocus: 'first', offset: 0 })
    expect(call.options().anchor).toBeTypeOf('function')
    expect((call.options().anchor as () => unknown)()).toEqual({ x: 60, y: 40 })
    expect(call.controller().isOpen).toBe(true)
  })

  it('opens from the button it is given, which then closes it and gets focus back', async () => {
    const gear = document.createElement('button')
    document.body.append(gear)
    try {
      await mountPopover({ source: gear })
      expect(popoverCall(usePopover).controller().source).toBe(gear)
      expect(gear.getAttribute('aria-expanded')).toBe('true')
    } finally {
      gear.remove()
    }
  })

  it('reports a close from mood-web (Escape, a press outside) as close at once, so a press right after opens it again', async () => {
    const w = await mountPopover()
    popoverCall(usePopover).controller().close()
    expect(w.emitted('close')).toHaveLength(1)
    await flushPromises()
    expect(w.emitted('close')).toHaveLength(1)
  })

  it('renders in place, not at the end of <body>', async () => {
    const w = await mountPopover()
    expect(w.get('[data-testid="quick-settings-popover"]').element).toBe(w.element)
    expect(document.body.lastElementChild).not.toBe(w.element)
  })
})
