import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'

// MediaPanel is reused across /s/<a>/media -> /s/<b>/media (SpaceView keeps the
// same instance while view === 'media'). A mount-only fetch would keep showing
// space A's media after switching to B; this guards the watch-driven refetch.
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
    theme: null, layout: null, cover: null, cover_display: null,
    cover_remix_id: null, visibility: 'private', default_visibility: null,
    default_license: null, backend_name: null, git_remote: null,
  }
}

const stubs = { EmptyState: true, LoadingPlaceholder: true, ErrorBanner: true }

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(listMedia).mockResolvedValue([] as never)
  vi.mocked(listSpaceMedia).mockResolvedValue([] as never)
})

describe('MediaPanel — refetch on space change', () => {
  it('reloads from the new space when the scope changes (no stale media)', async () => {
    const wrapper = mount(MediaPanel, { props: { scope: space('alpha') }, global: { stubs } })
    await flushPromises()
    expect(listSpaceMedia).toHaveBeenCalledWith('alpha')

    await wrapper.setProps({ scope: space('beta') })
    await flushPromises()
    expect(listSpaceMedia).toHaveBeenCalledWith('beta')
    expect(listSpaceMedia).toHaveBeenCalledTimes(2)
  })
})
