import { afterEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

vi.mock('@/api/client', () => ({
  listLibModules: vi.fn(async () => []),
  updateLibModule: vi.fn(),
  deleteLibModule: vi.fn(),
  listBundles: vi.fn(async () => []),
  searchPackages: vi.fn(async () => []),
  freezeBundle: vi.fn(),
}))
vi.mock('vue-router', () => ({
  useRoute: () => ({ params: {}, query: {} }),
  useRouter: () => ({ push: vi.fn() }),
}))

import LibraryPage from './LibraryPage.vue'

enableAutoUnmount(afterEach)

async function render() {
  const w = mount(LibraryPage, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { RouterLink: true },
    },
  })
  await flushPromises()
  return w
}

describe('library modules tab layout', () => {
  it('spans the content width like the Browse and install tab', async () => {
    const w = await render()
    expect(w.get('[data-testid="library-modules-tab"]').classes().some(c => c.startsWith('max-w'))).toBe(false)
  })

  it('lays the stat cards on the Home stat card columns', async () => {
    const w = await render()
    expect(w.get('[data-testid="library-stats"]').classes()).toEqual(
      expect.arrayContaining(['grid-cols-2', 'sm:grid-cols-3', 'lg:grid-cols-5']),
    )
  })

  it('keeps the empty state inside the list card', async () => {
    const w = await render()
    expect(w.text()).toContain('No library modules yet.')
  })
})
