import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

vi.mock('@/api/client', () => ({
  patchUserSettings: vi.fn().mockResolvedValue({ values: {}, restart_required: [] }),
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
}))

import { getUserPreferences, patchUserSettings } from '@/api/client'
import LayoutSection from './LayoutSection.vue'
import { useEditorPrefs } from '@/composables/useEditorPrefs'

const i18n = createI18n({ legacy: false, locale: 'en', messages: { en } })
const patchMock = vi.mocked(patchUserSettings)
const getMock = vi.mocked(getUserPreferences)

function makeLocalStorageMock(): Storage {
  const store = new Map<string, string>()
  return {
    getItem: key => store.get(key) ?? null,
    setItem: (key, value) => { store.set(key, String(value)) },
    removeItem: key => { store.delete(key) },
    clear: () => { store.clear() },
    get length() { return store.size },
    key: index => [...store.keys()][index] ?? null,
  }
}

beforeEach(() => {
  vi.useFakeTimers()
  vi.stubGlobal('localStorage', makeLocalStorageMock())
  patchMock.mockReset().mockResolvedValue({ values: {}, restart_required: [] })
  getMock.mockReset().mockResolvedValue({ preferences: {} })
})

afterEach(async () => {
  await vi.runOnlyPendingTimersAsync()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('LayoutSection persistence boundary', () => {
  it('updates the live split preview on input and persists only on release', async () => {
    const wrapper = mount(LayoutSection, { global: { plugins: [i18n] } })
    const row = wrapper.get('[data-setting-id="split-ratio"]')
    const slider = row.get('input[type="range"]')

    ;(slider.element as HTMLInputElement).value = '60'
    await slider.trigger('input')
    await vi.advanceTimersByTimeAsync(500)
    expect(patchMock).not.toHaveBeenCalled()
    expect((slider.element as HTMLInputElement).value).toBe('60')

    await slider.trigger('change')
    await vi.advanceTimersByTimeAsync(500)
    expect(patchMock).toHaveBeenCalledTimes(1)
    expect(patchMock).toHaveBeenCalledWith({ 'split-ratio': '60' })
  })

  it('adopts a server-loaded ratio while the row is clean', async () => {
    const wrapper = mount(LayoutSection, { global: { plugins: [i18n] } })
    getMock.mockResolvedValueOnce({ preferences: { 'split-ratio': '70' } })

    await useEditorPrefs().load()
    await wrapper.vm.$nextTick()

    expect((wrapper.get('[data-setting-id="split-ratio"] input[type="range"]').element as HTMLInputElement).value).toBe('70')
  })
})
