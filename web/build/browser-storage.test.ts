import { afterEach, expect, it, vi } from 'vitest'

// Browser modules read preferences during import, before beforeEach can stub
// storage. Node's server-side getters must not occupy these browser globals.
const initialStorage = {
  localStorage: globalThis.localStorage,
  sessionStorage: globalThis.sessionStorage,
}

afterEach(() => {
  vi.unstubAllGlobals()
  initialStorage.localStorage?.clear()
  initialStorage.sessionStorage?.clear()
})

it.each(['localStorage', 'sessionStorage'] as const)('%s uses browser storage before test setup', name => {
  const storage = initialStorage[name]
  expect(storage).toBeInstanceOf(Storage)
  storage.setItem('preference', 'dark')
  expect(window[name].getItem('preference')).toBe('dark')
  expect(storage.key(0)).toBe('preference')
  expect(storage.length).toBe(1)
  storage.removeItem('preference')
  expect(storage.getItem('preference')).toBeNull()
})

it('restores browser storage after a test replaces a global', () => {
  initialStorage.localStorage.setItem('preference', 'light')
  vi.stubGlobal('localStorage', { getItem: () => 'temporary' })
  vi.unstubAllGlobals()
  expect(localStorage).toBeInstanceOf(Storage)
  expect(localStorage.getItem('preference')).toBe('light')
})
