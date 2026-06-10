import { describe, it, expect, beforeEach, vi } from 'vitest'
import { ref, nextTick } from 'vue'
import { useContributors } from './useContributors'
import type { ContributorsResponse } from '@/api/types'

const mockResponse: ContributorsResponse = {
  contributors: [
    { identity: 'alice@localhost', user_id: 1, display_name: 'alice',
      edit_count: 3, last_seen: 1000, is_local: true },
    { identity: 'bob@external.com', user_id: null, display_name: 'Bob',
      edit_count: 1, last_seen: 500, is_local: false },
  ],
  last_editor: { identity: 'alice@localhost', user_id: 1, display_name: 'alice',
                 edit_count: 3, last_seen: 1000, is_local: true },
}

vi.mock('@/api/client', () => ({
  fetchContributors: vi.fn(() => Promise.resolve(mockResponse)),
}))

import { fetchContributors } from '@/api/client'
const mockFetch = vi.mocked(fetchContributors)

describe('useContributors', () => {
  beforeEach(() => { mockFetch.mockClear() })

  it('returns empty state before refresh()', () => {
    const space    = ref('docs')
    const category = ref('general')
    const slug     = ref('intro')
    const { contributors, lastEditor } = useContributors(space, category, slug)
    expect(contributors.value).toEqual([])
    expect(lastEditor.value).toBeNull()
  })

  it('fetches and exposes contributors after refresh()', async () => {
    const space    = ref('docs')
    const category = ref('general')
    const slug     = ref('intro')
    const { contributors, lastEditor, refresh } = useContributors(space, category, slug)

    await refresh()
    expect(mockFetch).toHaveBeenCalledWith('docs', 'general', 'intro')
    expect(contributors.value.length).toBe(2)
    expect(contributors.value[0]!.identity).toBe('alice@localhost')
    expect(lastEditor.value?.identity).toBe('alice@localhost')
  })

  it('refetches with new slug', async () => {
    const space    = ref('docs')
    const category = ref('general')
    const slug     = ref('intro')
    const { refresh } = useContributors(space, category, slug)
    await refresh()
    slug.value = 'deep-dive'
    await nextTick()
    await refresh()
    expect(mockFetch).toHaveBeenLastCalledWith('docs', 'general', 'deep-dive')
  })

  it('captures error message when fetch fails', async () => {
    mockFetch.mockRejectedValueOnce(new Error('boom'))
    const space    = ref('docs')
    const category = ref('general')
    const slug     = ref('intro')
    const { error, refresh } = useContributors(space, category, slug)
    await refresh()
    expect(error.value).toBe('boom')
  })

  it('skips fetch when slug is empty', async () => {
    const space    = ref('docs')
    const category = ref('general')
    const slug     = ref('')
    const { refresh } = useContributors(space, category, slug)
    await refresh()
    expect(mockFetch).not.toHaveBeenCalled()
  })
})
