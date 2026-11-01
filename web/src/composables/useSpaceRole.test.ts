import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { ref } from 'vue'
import { flushPromises } from '@vue/test-utils'
import { useSpaceRole, getWritableSpaceSlugs, __resetSpaceRoleCacheForTests } from './useSpaceRole'
import type { MySpacePermission } from '@/api/client'

vi.mock('@/api/client', () => ({
  getMySpacePermission: vi.fn(),
}))

import { getMySpacePermission } from '@/api/client'
const mockGet = vi.mocked(getMySpacePermission)

function makePublicPerm(overrides: Partial<MySpacePermission> = {}): MySpacePermission {
  return {
    space_visibility: 'public',
    role: null,
    can_read: true,
    can_write: false,
    can_customize: false,
    ...overrides,
  }
}

describe('useSpaceRole', () => {
  beforeEach(() => {
    __resetSpaceRoleCacheForTests()
    mockGet.mockReset()
    vi.useFakeTimers()
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  // ── Initial fetch ────────────────────────────────────────────────

  it('mount with valid slug triggers an immediate fetch', async () => {
    const perm = makePublicPerm({ role: 'author', can_write: true })
    mockGet.mockResolvedValue(perm)

    const slug = ref<string | null>('my-space')
    const sr = useSpaceRole(slug)
    // The watch({ immediate: true }) fires refresh() on creation.
    // flushPromises lets that async callback complete — no explicit refresh() needed.
    await flushPromises()

    expect(mockGet).toHaveBeenCalledOnce()
    expect(mockGet).toHaveBeenCalledWith('my-space')
    expect(sr.perm.value).toEqual(perm)
    expect(sr.canWrite.value).toBe(true)
  })

  // ── TTL cache ─────────────────────────────────────────────────────

  it('second refresh() within TTL uses cache (no second fetch)', async () => {
    mockGet.mockResolvedValue(makePublicPerm())

    const slug = ref<string | null>('my-space')
    const sr = useSpaceRole(slug)
    await flushPromises() // initial fetch (1 call)
    await sr.refresh()   // within TTL → cache hit, no new fetch

    expect(mockGet).toHaveBeenCalledOnce()
  })

  it('refresh(true) bypasses TTL and always fetches', async () => {
    const first = makePublicPerm({ role: null })
    const second = makePublicPerm({ role: 'author', can_write: true })
    mockGet.mockResolvedValueOnce(first).mockResolvedValueOnce(second)

    const slug = ref<string | null>('my-space')
    const sr = useSpaceRole(slug)
    await flushPromises()  // initial fetch → first perm (call #1)
    await sr.refresh(true) // force bypass → second perm (call #2)

    expect(mockGet).toHaveBeenCalledTimes(2)
    expect(sr.canWrite.value).toBe(true)
  })

  // ── spaceSlug change ──────────────────────────────────────────────

  it('changing spaceSlug triggers a new fetch for the new slug', async () => {
    mockGet.mockResolvedValue(makePublicPerm())

    const slug = ref<string | null>('space-a')
    useSpaceRole(slug)
    await flushPromises() // initial fetch for space-a (call #1)

    slug.value = 'space-b'
    await flushPromises() // watch fires for new slug (call #2)

    expect(mockGet).toHaveBeenCalledTimes(2)
    expect(mockGet).toHaveBeenNthCalledWith(1, 'space-a')
    expect(mockGet).toHaveBeenNthCalledWith(2, 'space-b')
  })

  // ── Null spaceSlug ────────────────────────────────────────────────

  it('null spaceSlug → no fetch, refs are null/false', async () => {
    const slug = ref<string | null>(null)
    const sr = useSpaceRole(slug)
    await flushPromises() // immediate watch fires but slug is null → early return

    expect(mockGet).not.toHaveBeenCalled()
    expect(sr.perm.value).toBeNull()
    expect(sr.role.value).toBeNull()
    expect(sr.canRead.value).toBe(false)
    expect(sr.canWrite.value).toBe(false)
  })

  // ── Error path ────────────────────────────────────────────────────

  it('API error sets error.value and clears perm', async () => {
    mockGet.mockRejectedValue(new Error('Network failure'))

    const slug = ref<string | null>('my-space')
    const sr = useSpaceRole(slug)
    await flushPromises()

    expect(sr.error.value).toBe('Network failure')
    expect(sr.perm.value).toBeNull()
    expect(sr.loading.value).toBe(false)
  })

  it('non-Error throw produces fallback message', async () => {
    mockGet.mockRejectedValue('plain string')

    const slug = ref<string | null>('my-space')
    const sr = useSpaceRole(slug)
    await flushPromises()

    expect(sr.error.value).toBe('Could not load space permission. Reload the page to try again.')
  })

  // ── Convenience computeds ────────────────────────────────────────

  it('canRead is true when perm.can_read is true', async () => {
    mockGet.mockResolvedValue(makePublicPerm({ can_read: true }))

    const slug = ref<string | null>('my-space')
    const sr = useSpaceRole(slug)
    await flushPromises()

    expect(sr.canRead.value).toBe(true)
  })

  it('canWrite is false for reader role', async () => {
    mockGet.mockResolvedValue(makePublicPerm({ role: 'reader', can_read: true, can_write: false }))

    const slug = ref<string | null>('priv-space')
    const sr = useSpaceRole(slug)
    await flushPromises()

    expect(sr.canWrite.value).toBe(false)
    expect(sr.role.value).toBe('reader')
  })

  // ── Per-space cache isolation ─────────────────────────────────────

  it('different space slugs use separate caches', async () => {
    const permA = makePublicPerm({ role: 'author', can_write: true })
    const permB = makePublicPerm({ role: null, can_write: false })
    mockGet.mockResolvedValueOnce(permA).mockResolvedValueOnce(permB)

    const slugA = ref<string | null>('space-a')
    const slugB = ref<string | null>('space-b')
    // Create both composables — each immediate watch fires refresh() concurrently.
    const srA = useSpaceRole(slugA)
    const srB = useSpaceRole(slugB)
    await flushPromises() // both async callbacks resolve

    expect(srA.canWrite.value).toBe(true)
    expect(srB.canWrite.value).toBe(false)
    expect(mockGet).toHaveBeenCalledTimes(2)
  })
})

describe('getWritableSpaceSlugs', () => {
  beforeEach(() => {
    __resetSpaceRoleCacheForTests()
    mockGet.mockReset()
  })

  it('empty input returns empty set without fetching', async () => {
    const result = await getWritableSpaceSlugs([])
    expect(result.size).toBe(0)
    expect(mockGet).not.toHaveBeenCalled()
  })

  it('returns only slugs where can_write is true', async () => {
    mockGet.mockImplementation((slug: string) => {
      const can_write = slug === 'writable-a' || slug === 'writable-b'
      return Promise.resolve(makePublicPerm({ can_write, role: can_write ? 'author' : null }))
    })

    const result = await getWritableSpaceSlugs(['writable-a', 'readonly', 'writable-b'])
    expect(result).toEqual(new Set(['writable-a', 'writable-b']))
  })

  it('excludes slugs whose permission fetch rejects (e.g. 404 on private space)', async () => {
    mockGet.mockImplementation((slug: string) => {
      if (slug === 'private') return Promise.reject(new Error('404'))
      return Promise.resolve(makePublicPerm({ can_write: true, role: 'author' }))
    })

    const result = await getWritableSpaceSlugs(['public', 'private'])
    expect(result).toEqual(new Set(['public']))
  })

  it('cache hits skip the network', async () => {
    mockGet.mockResolvedValue(makePublicPerm({ can_write: true, role: 'author' }))

    const first = await getWritableSpaceSlugs(['a', 'b'])
    expect(first).toEqual(new Set(['a', 'b']))
    expect(mockGet).toHaveBeenCalledTimes(2)

    const second = await getWritableSpaceSlugs(['a', 'b'])
    expect(second).toEqual(new Set(['a', 'b']))
    // No additional fetches — cached.
    expect(mockGet).toHaveBeenCalledTimes(2)
  })

  it('shares cache with useSpaceRole — slug previously fetched via composable is not re-fetched', async () => {
    mockGet.mockResolvedValue(makePublicPerm({ can_write: true, role: 'author' }))

    const slug = ref<string | null>('shared')
    useSpaceRole(slug)
    await flushPromises()
    expect(mockGet).toHaveBeenCalledTimes(1)

    const result = await getWritableSpaceSlugs(['shared'])
    expect(result).toEqual(new Set(['shared']))
    // Cache hit — still only one call total.
    expect(mockGet).toHaveBeenCalledTimes(1)
  })
})
