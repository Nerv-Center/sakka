import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

vi.mock('@/api/client', () => ({
  patchUserSettings: vi.fn().mockResolvedValue({ values: {}, restart_required: [] }),
  getUserPreferences: vi.fn().mockResolvedValue({ preferences: {} }),
}))

import { getUserPreferences, patchUserSettings } from '@/api/client'
import EditorSection from './EditorSection.vue'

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

describe('EditorSection', () => {
  it('the Writing card sets the paste mode at once', async () => {
    const wrapper = mount(EditorSection, { global: { plugins: [i18n] } })

    const text = wrapper.text()
    const writing = text.indexOf('Writing')
    expect(writing).toBeGreaterThanOrEqual(0)
    expect(writing).toBeLessThan(text.indexOf('Code editor'))

    const row = wrapper.get('[data-setting-id="paste-mode"]')
    expect(row.text()).toContain('Ctrl+V pastes')
    const plain = row.findAll('button[role="radio"]').find(button => button.text() === 'As plain text')
    expect(plain).toBeDefined()
    await plain!.trigger('click')
    await vi.advanceTimersByTimeAsync(500)

    expect(patchMock).toHaveBeenCalledTimes(1)
    expect(patchMock).toHaveBeenCalledWith({ 'paste-mode': 'plain' })
    expect(localStorage.getItem('sakka-editor-paste-mode')).toBe('plain')
  })
})
