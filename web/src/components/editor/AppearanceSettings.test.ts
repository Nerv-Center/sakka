import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

vi.mock('@/api/client', () => ({
  patchUserSettings: vi.fn().mockResolvedValue({ values: {}, restart_required: [] }),
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
}))

import { patchUserSettings } from '@/api/client'
import AppearanceSettings from './AppearanceSettings.vue'

const i18n = createI18n({ legacy: false, locale: 'en', messages: { en } })
const patchMock = vi.mocked(patchUserSettings)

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
})

afterEach(async () => {
  await vi.runOnlyPendingTimersAsync()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('AppearanceSettings persistence', () => {
  it('keeps the color picker and persists its terminal change through the row', async () => {
    const wrapper = mount(AppearanceSettings, { global: { plugins: [i18n] } })
    const row = wrapper.get('[data-setting-id="admin-theme-seed"]')
    const input = row.get('input.hex-input')

    await input.setValue('#123456')
    expect(patchMock).not.toHaveBeenCalled()
    await input.trigger('blur')
    expect(input.attributes('disabled')).toBeDefined()
    await vi.advanceTimersByTimeAsync(500)
    await flushPromises()

    expect(patchMock).toHaveBeenCalledWith({ 'admin-theme-seed': '#123456' })
    expect(localStorage.getItem('admin-theme-seed')).toBe('#123456')
    expect(input.attributes('disabled')).toBeUndefined()
  })
})
