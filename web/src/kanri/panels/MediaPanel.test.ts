import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount, config } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'

config.global.plugins = [createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })]

// MediaPanel fetches its scope's media on mount. The space-change refetch is
// handled structurally by SpaceView's :key (which remounts the panel) — see
// SpaceView.test.ts — so the panel itself just needs to load the right space.
vi.mock('@/api/client', () => ({
  listMedia: vi.fn(),
  listSpaceMedia: vi.fn(),
}))

import MediaPanel from './MediaPanel.vue'
import { listMedia, listSpaceMedia } from '@/api/client'

enableAutoUnmount(afterEach)

function space(slug: string) {
  return {
    slug, name: slug, space_type: 'blog', description: '',
    category_count: 0,
    theme: null, layout: null, cover: null,
    cover_remix_id: null, visibility: 'private' as const, default_visibility: null,
    default_license: null, backend_name: null, git_remote: null,
  }
}

const stubs = { EmptyState: true, LoadingPlaceholder: true, ErrorBanner: true }

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(listMedia).mockResolvedValue([] as never)
  vi.mocked(listSpaceMedia).mockResolvedValue([] as never)
})

describe('MediaPanel', () => {
  it('fetches the scoped space media on mount', async () => {
    mount(MediaPanel, { props: { scope: space('alpha') }, global: { stubs } })
    await flushPromises()
    expect(listSpaceMedia).toHaveBeenCalledWith('alpha')
  })
})
