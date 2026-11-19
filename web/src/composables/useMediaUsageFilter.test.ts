import { beforeEach, describe, expect, it, vi } from 'vitest'
import { effectScope, nextTick, ref } from 'vue'
import { flushPromises } from '@vue/test-utils'
import { listReadablePosts, listSpacePosts } from '@/api/client'
import { listAdminMedia } from '@/api/media'
import type { AdminMediaEntry } from '@/api/types'
import { useMediaUsageFilter } from './useMediaUsageFilter'

vi.mock('@/api/client', () => ({ listReadablePosts: vi.fn(), listSpacePosts: vi.fn() }))
vi.mock('@/api/media', () => ({ listAdminMedia: vi.fn() }))

function entry(filename: string, count: number): AdminMediaEntry {
  return { filename, content_type: 'image/png', size: 1, sha256: 'x', uploaded_at: 1, url: `/media/${filename}`,
    backend: 'local', backend_kind: 'local', is_private: false, used_in: { count, posts: [] } }
}

function setup(space = 'all') {
  const activeSpace = ref(space)
  const error = ref('')
  const filter = effectScope().run(() => useMediaUsageFilter(activeSpace, error))!
  return { activeSpace, error, filter }
}

describe('useMediaUsageFilter', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(listReadablePosts).mockResolvedValue([])
    vi.mocked(listSpacePosts).mockResolvedValue([])
  })

  it('resets the post and reloads the options when the space tab changes', async () => {
    vi.mocked(listAdminMedia).mockResolvedValue([entry('a.png', 1)])
    const { activeSpace, filter } = setup()
    await filter.loadPostOptions()
    expect(listReadablePosts).toHaveBeenCalledTimes(1)
    filter.post.value = 'news/general/one'
    await flushPromises()
    expect(filter.apply([entry('a.png', 1), entry('b.png', 0)]).map(f => f.filename)).toEqual(['a.png'])

    activeSpace.value = 'news'
    await nextTick()
    await flushPromises()
    expect(filter.post.value).toBe('')
    expect(listSpacePosts).toHaveBeenCalledWith('news')
    expect(filter.apply([entry('a.png', 1), entry('b.png', 0)])).toHaveLength(2)
  })

  it('offers draft posts on the All tab', async () => {
    vi.mocked(listReadablePosts).mockResolvedValue([{ space: 'news', category: 'general', slug: 'rota', title: 'Night rota', draft: true }] as never)
    const { filter } = setup()
    await filter.loadPostOptions()
    expect(filter.postOptions.value).toEqual([{ value: 'news/general/rota', label: 'Night rota' }])
  })

  it('leaves the filter off when the post request fails', async () => {
    vi.mocked(listAdminMedia).mockRejectedValue(new Error('Post not found'))
    const { error, filter } = setup()
    filter.post.value = 'news/general/gone'
    await flushPromises()
    const files = [entry('a.png', 1), entry('b.png', 0)]
    expect(filter.apply(files)).toEqual(files)
    expect(error.value).toBe('Post not found')
  })
})
