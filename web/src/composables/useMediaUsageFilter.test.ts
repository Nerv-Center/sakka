import { beforeEach, describe, expect, it, vi } from 'vitest'
import { effectScope, nextTick, ref } from 'vue'
import { flushPromises } from '@vue/test-utils'
import { listEveryReadablePost as listReadablePosts, listEverySpacePost as listSpacePosts } from '@/api/post-lists'
import { listAdminMedia } from '@/api/media'
import type { AdminMediaEntry } from '@/api/types'
import { useMediaUsageFilter } from './useMediaUsageFilter'

vi.mock('@/api/post-lists', () => ({ listEveryReadablePost: vi.fn(), listEverySpacePost: vi.fn() }))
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
    expect(filter.post.value).toBe('')
  })

  it('ignores a post list failure for a tab that is no longer shown', async () => {
    let fail!: (e: Error) => void
    vi.mocked(listReadablePosts).mockReturnValue(new Promise((_, reject) => { fail = reject }))
    const { activeSpace, error, filter } = setup()
    const loading = filter.loadPostOptions()
    activeSpace.value = 'news'
    await nextTick()
    fail(new Error('Server error'))
    await loading
    await flushPromises()
    expect(error.value).toBe('')
  })

  it('ignores the files of a post chosen before the current one', async () => {
    let resolveA!: (files: AdminMediaEntry[]) => void
    vi.mocked(listAdminMedia)
      .mockReturnValueOnce(new Promise(resolve => { resolveA = resolve }))
      .mockResolvedValueOnce([entry('b.png', 1)])
    const { filter } = setup()
    filter.post.value = 'news/general/a'
    await nextTick()
    filter.post.value = 'news/general/b'
    await flushPromises()
    resolveA([entry('a.png', 1)])
    await flushPromises()
    expect(filter.apply([entry('a.png', 1), entry('b.png', 1)]).map(f => f.filename)).toEqual(['b.png'])
  })
})
