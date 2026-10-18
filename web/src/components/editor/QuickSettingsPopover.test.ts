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

import QuickSettingsPopover from './QuickSettingsPopover.vue'
import { getUserPreferences, patchUserSettings } from '@/api/client'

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

// QuickSettingsPopover renders via <Teleport to="body">; stub it out so the
// teleported content stays in the wrapper's own tree and is reachable via
// w.find/get (see ConfirmModal.test.ts / EditorDialog.test.ts). RouterLink is
// stubbed the same way CardStyleLibrary.test.ts does, so `to` falls through
// as a plain attribute on the rendered <a> without needing a real router.
//
// Note: with Teleport stubbed, Vue does not preserve DOM node identity across
// a reactive re-render the way it does under a real Teleport (verified: two
// `w.find()` calls for the same element return different underlying nodes
// after a state change). Tests below always re-query after an interaction
// rather than reusing a wrapper captured beforehand — asserting through a
// stale wrapper silently reads the pre-update attributes.
async function mountPopover(props: Record<string, unknown> = {}) {
  const w = mount(QuickSettingsPopover, {
    props: { top: 40, left: 60, ...props },
    global: { stubs: { Teleport: true, RouterLink: { template: '<a><slot/></a>' } } },
  })
  await flushPromises()
  return w
}

beforeEach(() => {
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

  it('Escape closes the popover', async () => {
    const w = await mountPopover()
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    expect(w.emitted('close')).toHaveLength(1)
  })

  it('a click outside the popover closes it', async () => {
    const w = await mountPopover()
    // The outside-click listener attaches one macrotask after mount; let it.
    await vi.advanceTimersByTimeAsync(0)
    document.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    expect(w.emitted('close')).toHaveLength(1)
  })

  it('the click that opened the popover does not immediately close it', async () => {
    // The opening click is still mid-dispatch when the popover mounts, and
    // Vue's scheduler flush lands between listener invocations — so a
    // document listener attached synchronously in onMounted receives that
    // same click's bubble and self-closes the popover the moment it opens.
    // The attach is deferred one macrotask; a click landing before that
    // boundary (here: dispatched straight after mount, same task) must be
    // ignored, while any later click still closes.
    const w = await mountPopover()
    document.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    expect(w.emitted('close')).toBeUndefined()

    await vi.advanceTimersByTimeAsync(0)
    document.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    expect(w.emitted('close')).toHaveLength(1)
  })
})
