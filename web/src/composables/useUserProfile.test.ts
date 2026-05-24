import { describe, it, expect, beforeEach, vi } from 'vitest'
import { ref } from 'vue'
import { useUserProfile } from './useUserProfile'
import type { UserProfileResponse } from '@/api/types'

const mockProfile: UserProfileResponse = {
  identity:          'alice@my-sakka.example.com',
  user_id:           1,
  display_name:      'alice',
  is_local:          true,
  member_since:      1700000000,
  posts_contributed: [
    { space: 'docs', category: 'general', slug: 'intro',
      title: 'Intro', last_seen: 2000, edit_count: 3 },
  ],
}

vi.mock('@/api/client', () => ({
  fetchUserProfile: vi.fn(() => Promise.resolve(mockProfile)),
}))

import { fetchUserProfile } from '@/api/client'
const mockFetch = vi.mocked(fetchUserProfile)

describe('useUserProfile', () => {
  beforeEach(() => {
    mockFetch.mockClear()
    mockFetch.mockResolvedValue(mockProfile)
  })

  it('returns null profile before refresh()', () => {
    const id = ref('alice@my-sakka.example.com')
    const { profile, notFound } = useUserProfile(id)
    expect(profile.value).toBeNull()
    expect(notFound.value).toBe(false)
  })

  it('fetches and exposes profile after refresh()', async () => {
    const id = ref('alice@my-sakka.example.com')
    const { profile, refresh } = useUserProfile(id)
    await refresh()
    expect(profile.value?.identity).toBe('alice@my-sakka.example.com')
    expect(profile.value?.posts_contributed.length).toBe(1)
  })

  it('flags notFound when API returns the not-found sentinel', async () => {
    mockFetch.mockRejectedValueOnce(new Error('not-found'))
    const id = ref('ghost@nowhere.example')
    const { profile, notFound, refresh } = useUserProfile(id)
    await refresh()
    expect(profile.value).toBeNull()
    expect(notFound.value).toBe(true)
  })

  it('captures non-404 errors as error message', async () => {
    mockFetch.mockRejectedValueOnce(new Error('500 server error'))
    const id = ref('alice@my-sakka.example.com')
    const { error, refresh } = useUserProfile(id)
    await refresh()
    expect(error.value).toBe('500 server error')
  })

  it('skips fetch when identity is empty', async () => {
    const id = ref('')
    const { refresh } = useUserProfile(id)
    await refresh()
    expect(mockFetch).not.toHaveBeenCalled()
  })
})
