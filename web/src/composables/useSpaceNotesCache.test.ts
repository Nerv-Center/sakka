import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { ref } from 'vue'
import { useSpaceNotesCache, __resetSpaceNotesCacheForTests } from './useSpaceNotesCache'
import type { PostLight } from '@/api/types'

vi.mock('@/api/client', () => ({
  listPostsLight: vi.fn(),
}))

import { listPostsLight } from '@/api/client'
const mockListPostsLight = vi.mocked(listPostsLight)

function makeNotes(overrides: Partial<PostLight>[] = []): PostLight[] {
  return overrides.map((o, i) => ({
    slug: o.slug ?? `note-${i}`,
    title: o.title ?? `Note ${i}`,
    category_slug: o.category_slug ?? 'general',
    updated_at: o.updated_at ?? 1000 - i,
    tags: o.tags ?? [],
    parent_category: o.parent_category ?? null,
    parent_slug: o.parent_slug ?? null,
  }))
}

describe('useSpaceNotesCache', () => {
  beforeEach(() => {
    __resetSpaceNotesCacheForTests()
    mockListPostsLight.mockReset()
    vi.useFakeTimers()
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  // ── First fetch ───────────────────────────────────────────────────

  it('first refresh() fetches via the API', async () => {
    const spaceSlug = ref<string | null>('my-space')
    const notes = makeNotes([{ slug: 'hello' }])
    mockListPostsLight.mockResolvedValue(notes)

    const cache = useSpaceNotesCache(spaceSlug)
    await cache.refresh()

    expect(mockListPostsLight).toHaveBeenCalledOnce()
    expect(mockListPostsLight).toHaveBeenCalledWith('my-space')
    expect(cache.notes.value).toEqual(notes)
  })

  // ── Soft-stale window: reuses cache ──────────────────────────────

  it('second refresh() within REFETCH_MS reuses cache (no extra fetch)', async () => {
    const spaceSlug = ref<string | null>('my-space')
    mockListPostsLight.mockResolvedValue(makeNotes([{ slug: 'a' }]))

    const cache = useSpaceNotesCache(spaceSlug)
    await cache.refresh()
    await cache.refresh()

    expect(mockListPostsLight).toHaveBeenCalledOnce()
  })

  // ── force=true bypasses the stale window ─────────────────────────

  it('refresh(true) always fetches, even within REFETCH_MS', async () => {
    const spaceSlug = ref<string | null>('my-space')
    const first = makeNotes([{ slug: 'first' }])
    const second = makeNotes([{ slug: 'second' }])
    mockListPostsLight
      .mockResolvedValueOnce(first)
      .mockResolvedValueOnce(second)

    const cache = useSpaceNotesCache(spaceSlug)
    await cache.refresh()
    await cache.refresh(true)

    expect(mockListPostsLight).toHaveBeenCalledTimes(2)
    expect(cache.notes.value).toEqual(second)
  })

  // ── slugs computed ────────────────────────────────────────────────

  it('slugs computed updates when notes change', async () => {
    const spaceSlug = ref<string | null>('my-space')
    const notes = makeNotes([{ slug: 'alpha' }, { slug: 'beta' }])
    mockListPostsLight.mockResolvedValue(notes)

    const cache = useSpaceNotesCache(spaceSlug)
    expect(cache.slugs.value.size).toBe(0)

    await cache.refresh()

    expect(cache.slugs.value.has('alpha')).toBe(true)
    expect(cache.slugs.value.has('beta')).toBe(true)
    expect(cache.slugs.value.has('gamma')).toBe(false)
  })

  // ── Per-space isolation ───────────────────────────────────────────

  it('different spaceSlug values use separate caches', async () => {
    const spaceA = ref<string | null>('space-a')
    const spaceB = ref<string | null>('space-b')
    const notesA = makeNotes([{ slug: 'note-a' }])
    const notesB = makeNotes([{ slug: 'note-b' }])
    mockListPostsLight
      .mockResolvedValueOnce(notesA)
      .mockResolvedValueOnce(notesB)

    const cacheA = useSpaceNotesCache(spaceA)
    const cacheB = useSpaceNotesCache(spaceB)
    await cacheA.refresh()
    await cacheB.refresh()

    expect(cacheA.notes.value).toEqual(notesA)
    expect(cacheB.notes.value).toEqual(notesB)
    expect(mockListPostsLight).toHaveBeenCalledTimes(2)
  })

  // ── API error handling ────────────────────────────────────────────

  it('API error sets error.value and leaves notes empty', async () => {
    const spaceSlug = ref<string | null>('my-space')
    mockListPostsLight.mockRejectedValue(new Error('Network failure'))

    const cache = useSpaceNotesCache(spaceSlug)
    await cache.refresh()

    expect(cache.error.value).toBe('Network failure')
    expect(cache.notes.value).toEqual([])
    expect(cache.loading.value).toBe(false)
  })

  it('non-Error throws produce a fallback message', async () => {
    const spaceSlug = ref<string | null>('my-space')
    mockListPostsLight.mockRejectedValue('plain string error')

    const cache = useSpaceNotesCache(spaceSlug)
    await cache.refresh()

    expect(cache.error.value).toBe('Could not load notes. Reload the page to try again.')
  })

  // ── invalidate(slug) ──────────────────────────────────────────────

  it('invalidate(slug) clears that space cache so next refresh re-fetches', async () => {
    const spaceSlug = ref<string | null>('my-space')
    mockListPostsLight
      .mockResolvedValueOnce(makeNotes([{ slug: 'first' }]))
      .mockResolvedValueOnce(makeNotes([{ slug: 'second' }]))

    const cache = useSpaceNotesCache(spaceSlug)
    await cache.refresh()
    cache.invalidate('my-space')
    await cache.refresh()

    expect(mockListPostsLight).toHaveBeenCalledTimes(2)
  })

  // ── invalidate() clears all ───────────────────────────────────────

  it('invalidate() with no args clears all spaces caches', async () => {
    const spaceA = ref<string | null>('space-a')
    const spaceB = ref<string | null>('space-b')
    mockListPostsLight.mockResolvedValue(makeNotes([]))

    const cacheA = useSpaceNotesCache(spaceA)
    const cacheB = useSpaceNotesCache(spaceB)
    await cacheA.refresh()
    await cacheB.refresh()

    // Now clear all
    cacheA.invalidate()

    // Fresh instances for same spaces should re-fetch
    const cacheA2 = useSpaceNotesCache(spaceA)
    const cacheB2 = useSpaceNotesCache(spaceB)
    await cacheA2.refresh()
    await cacheB2.refresh()

    // 2 initial + 2 after invalidate = 4 total
    expect(mockListPostsLight).toHaveBeenCalledTimes(4)
  })

  // ── Null spaceSlug ────────────────────────────────────────────────

  it('null spaceSlug produces empty notes without fetching', async () => {
    const spaceSlug = ref<string | null>(null)
    const cache = useSpaceNotesCache(spaceSlug)
    await cache.refresh()

    expect(mockListPostsLight).not.toHaveBeenCalled()
    expect(cache.notes.value).toEqual([])
  })

  // ── Logout event clears all caches ───────────────────────────────

  it('sakka:logout event clears all space caches', async () => {
    const spaceSlug = ref<string | null>('my-space')
    mockListPostsLight
      .mockResolvedValueOnce(makeNotes([{ slug: 'user-a-note' }]))
      .mockResolvedValueOnce(makeNotes([{ slug: 'user-b-note' }]))

    const cache = useSpaceNotesCache(spaceSlug)
    await cache.refresh()
    // Verify the first user's data is cached (no re-fetch)
    expect(mockListPostsLight).toHaveBeenCalledOnce()

    // Simulate logout — cache must be wiped
    window.dispatchEvent(new Event('sakka:logout'))

    // Next refresh must re-fetch (cache was cleared)
    await cache.refresh()
    expect(mockListPostsLight).toHaveBeenCalledTimes(2)
    expect(cache.notes.value[0]!.slug).toBe('user-b-note')
  })

  it('cross-user isolation: user B data replaces user A after logout event', async () => {
    const spaceSlug = ref<string | null>('shared-space')
    const userANotes = makeNotes([{ slug: 'user-a-private' }])
    const userBNotes = makeNotes([{ slug: 'user-b-note' }])
    mockListPostsLight
      .mockResolvedValueOnce(userANotes)
      .mockResolvedValueOnce(userBNotes)

    // User A populates the cache
    const cacheA = useSpaceNotesCache(spaceSlug)
    await cacheA.refresh()
    expect(cacheA.notes.value).toEqual(userANotes)

    // Logout clears the cache
    window.dispatchEvent(new Event('sakka:logout'))

    // User B fetches fresh data for the same space
    const cacheB = useSpaceNotesCache(spaceSlug)
    await cacheB.refresh()
    expect(cacheB.notes.value).toEqual(userBNotes)
    expect(cacheB.notes.value[0]!.slug).toBe('user-b-note')
    // User A's slug must not be present
    expect(cacheB.notes.value.some(n => n.slug === 'user-a-private')).toBe(false)
  })

  // ── Shared ref per space (Fix 1) ─────────────────────────────────

  it('two instances for the same space share the same notes after refresh', async () => {
    const slug = ref<string | null>('shared-space')
    const notes = makeNotes([{ slug: 'shared-note' }])
    mockListPostsLight.mockResolvedValue(notes)

    const cacheA = useSpaceNotesCache(slug)
    const cacheB = useSpaceNotesCache(slug)

    await cacheA.refresh()

    // Both should see the result — they share the same underlying entry.notes ref
    expect(cacheA.notes.value).toEqual(notes)
    expect(cacheB.notes.value).toEqual(notes)
    // Only one fetch should have happened
    expect(mockListPostsLight).toHaveBeenCalledOnce()
  })

  it('refresh on one instance updates the other instance for the same space', async () => {
    const slug = ref<string | null>('my-space')
    const first = makeNotes([{ slug: 'first' }])
    const second = makeNotes([{ slug: 'second' }])
    mockListPostsLight
      .mockResolvedValueOnce(first)
      .mockResolvedValueOnce(second)

    const cacheA = useSpaceNotesCache(slug)
    const cacheB = useSpaceNotesCache(slug)

    await cacheA.refresh()
    expect(cacheA.notes.value).toEqual(first)
    expect(cacheB.notes.value).toEqual(first)  // B also sees A's fetch

    await cacheA.refresh(true)  // force re-fetch
    expect(cacheA.notes.value).toEqual(second)
    expect(cacheB.notes.value).toEqual(second)  // B sees the update immediately
  })

  it('refresh on space A does not affect space B notes', async () => {
    const slugA = ref<string | null>('space-a')
    const slugB = ref<string | null>('space-b')
    const notesA = makeNotes([{ slug: 'note-a' }])
    const notesB = makeNotes([{ slug: 'note-b' }])
    mockListPostsLight
      .mockResolvedValueOnce(notesA)
      .mockResolvedValueOnce(notesB)

    const cacheA = useSpaceNotesCache(slugA)
    const cacheB = useSpaceNotesCache(slugB)

    await cacheA.refresh()
    await cacheB.refresh()

    expect(cacheA.notes.value).toEqual(notesA)
    expect(cacheB.notes.value).toEqual(notesB)
    expect(mockListPostsLight).toHaveBeenCalledTimes(2)
  })

  // ── loading flag lifecycle ────────────────────────────────────────

  it('loading is true during fetch and false after', async () => {
    const spaceSlug = ref<string | null>('my-space')
    let resolveNotes!: (v: PostLight[]) => void
    mockListPostsLight.mockReturnValue(
      new Promise<PostLight[]>(res => { resolveNotes = res }),
    )

    const cache = useSpaceNotesCache(spaceSlug)
    const fetchPromise = cache.refresh()

    expect(cache.loading.value).toBe(true)

    resolveNotes(makeNotes([]))
    await fetchPromise

    expect(cache.loading.value).toBe(false)
  })
})
