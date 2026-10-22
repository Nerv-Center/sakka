import { describe, it, expect, vi, beforeEach } from 'vitest'
import { ref } from 'vue'
import { useTemplates, TEMPLATES_CATEGORY } from './useTemplates'

vi.mock('@/api/client', () => ({
  listPosts: vi.fn(),
  getPost: vi.fn(),
}))
import { listPosts, getPost } from '@/api/client'
const mockListPosts = vi.mocked(listPosts)
const mockGetPost = vi.mocked(getPost)

function makePostInfo(slug: string, title: string) {
  return {
    slug, title,
    date: '2026-01-01', tags: [], summary: null, draft: false,
    content_type: 'post' as const, publish_at: null, visibility: 'private' as const, sticky: false,
  }
}
function makePostFull(slug: string, title: string, body: string) {
  return { ...makePostInfo(slug, title), body }
}

describe('useTemplates', () => {
  beforeEach(() => { vi.clearAllMocks() })

  it('starts with empty templates and loaded=false', () => {
    const spaceSlug = ref('myspace')
    mockListPosts.mockResolvedValue([])
    const { templates, loaded } = useTemplates(spaceSlug)
    expect(templates.value).toEqual([])
    expect(loaded.value).toBe(false)
  })

  it('fetches templates from _templates category', async () => {
    const spaceSlug = ref('myspace')
    mockListPosts.mockResolvedValue([
      makePostInfo('morning', 'Morning Pages'),
      makePostInfo('standup', 'Daily Standup'),
    ])
    mockGetPost.mockImplementation((_s, _c, slug) => {
      if (slug === 'morning') return Promise.resolve(makePostFull('morning', 'Morning Pages', '## Morning\n\n'))
      return Promise.resolve(makePostFull('standup', 'Daily Standup', '## Standup\n\n'))
    })

    const { templates, loaded, refresh } = useTemplates(spaceSlug)
    await refresh()

    expect(mockListPosts).toHaveBeenCalledWith('myspace', TEMPLATES_CATEGORY)
    expect(templates.value).toHaveLength(2)
    expect(templates.value[0]).toEqual({ slug: 'morning', title: 'Morning Pages', body: '## Morning\n\n' })
    expect(loaded.value).toBe(true)
  })

  it('returns empty array when _templates category does not exist (error)', async () => {
    const spaceSlug = ref('myspace')
    mockListPosts.mockRejectedValue(new Error('not found'))

    const { templates, loaded, refresh } = useTemplates(spaceSlug)
    await refresh()

    expect(templates.value).toEqual([])
    expect(loaded.value).toBe(true)
  })

  it('returns empty array when _templates category is empty', async () => {
    const spaceSlug = ref('myspace')
    mockListPosts.mockResolvedValue([])

    const { templates, loaded, refresh } = useTemplates(spaceSlug)
    await refresh()

    expect(templates.value).toEqual([])
    expect(loaded.value).toBe(true)
  })

  it('getBySlug returns the body for a known slug', async () => {
    const spaceSlug = ref('myspace')
    mockListPosts.mockResolvedValue([makePostInfo('daily', 'Daily')])
    mockGetPost.mockResolvedValue(makePostFull('daily', 'Daily', '## Daily\n\n'))

    const { getBySlug, refresh } = useTemplates(spaceSlug)
    await refresh()

    expect(getBySlug('daily')).toBe('## Daily\n\n')
  })

  it('getBySlug returns empty string for unknown slug', async () => {
    const spaceSlug = ref('myspace')
    mockListPosts.mockResolvedValue([])

    const { getBySlug, refresh } = useTemplates(spaceSlug)
    await refresh()

    expect(getBySlug('nonexistent')).toBe('')
  })

  it('does nothing when spaceSlug is empty', async () => {
    const spaceSlug = ref('')
    const { templates, refresh } = useTemplates(spaceSlug)
    await refresh()

    expect(mockListPosts).not.toHaveBeenCalled()
    expect(templates.value).toEqual([])
  })
})
