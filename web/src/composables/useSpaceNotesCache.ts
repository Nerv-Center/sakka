import { ref, computed, type Ref } from 'vue'
import { listPostsLight } from '@/api/client'
import type { PostLight } from '@/api/types'

interface CacheEntry {
  fetchedAt: number
  notes: PostLight[]
}

const caches = new Map<string, CacheEntry>()
const REFETCH_MS = 60_000  // 1 minute soft-stale window

/**
 * Per-space cache of lightweight note records, used by [[ autocomplete and
 * (Phase 4) NavigatorPanel. Module-level singleton store keyed by space slug.
 *
 * Components call `refresh()` on mount and `refresh(true)` after a write
 * (save / create / delete) to invalidate the cache for the current space.
 */
export function useSpaceNotesCache(spaceSlug: Ref<string | null>) {
  const notes = ref<PostLight[]>([])
  const loading = ref(false)
  const error = ref<string | null>(null)

  const slugs = computed(() => new Set(notes.value.map(n => n.slug)))

  async function refresh(force = false): Promise<void> {
    const slug = spaceSlug.value
    if (!slug) {
      notes.value = []
      return
    }
    const cached = caches.get(slug)
    if (!force && cached && Date.now() - cached.fetchedAt < REFETCH_MS) {
      notes.value = cached.notes
      return
    }
    loading.value = true
    error.value = null
    try {
      const fresh = await listPostsLight(slug)
      caches.set(slug, { fetchedAt: Date.now(), notes: fresh })
      notes.value = fresh
    } catch (e: unknown) {
      error.value = e instanceof Error ? e.message : 'Failed to load notes'
    } finally {
      loading.value = false
    }
  }

  function invalidate(slug?: string): void {
    if (slug) caches.delete(slug)
    else caches.clear()
  }

  return { notes, slugs, loading, error, refresh, invalidate }
}

// Invalidate all space caches on logout so stale data from the previous user
// is never served to the next user who logs in on the same browser tab.
// Event-hook approach avoids a circular dependency between this module and useAuth.
if (typeof window !== 'undefined') {
  window.addEventListener('sakka:logout', () => {
    caches.clear()
  })
}

// Test-only: reset the module cache between tests.
export function __resetSpaceNotesCacheForTests() {
  caches.clear()
}
