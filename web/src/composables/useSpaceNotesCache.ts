import { ref, computed, type Ref } from 'vue'
import { listPostsLight } from '@/api/client'
import type { PostLight } from '@/api/types'

interface CacheEntry {
  fetchedAt: number
  notes: Ref<PostLight[]>  // promoted: all callers sharing same space share this ref
}

const caches = new Map<string, CacheEntry>()
const REFETCH_MS = 60_000  // 1 minute soft-stale window

function getOrCreateEntry(slug: string): CacheEntry {
  let entry = caches.get(slug)
  if (!entry) {
    entry = { fetchedAt: 0, notes: ref<PostLight[]>([]) }
    caches.set(slug, entry)
  }
  return entry
}

/**
 * Per-space cache of lightweight note records, used by [[ autocomplete and
 * NavigatorPanel. Module-level singleton store keyed by space slug.
 *
 * All callers passing the same spaceSlug share the SAME `notes` ref via the
 * module entry — when one calls `refresh()`, all consumers update immediately
 * without waiting for a second read from the cache.
 *
 * Components call `refresh()` on mount and `refresh(true)` after a write
 * (save / create / delete) to invalidate the cache for the current space.
 */
export function useSpaceNotesCache(spaceSlug: Ref<string | null>) {
  const loading = ref(false)
  const error = ref<string | null>(null)

  // Computed: which cache entry is active right now.
  // When spaceSlug changes (space switch), this re-evaluates automatically.
  const activeEntry = computed<CacheEntry | null>(() =>
    spaceSlug.value ? getOrCreateEntry(spaceSlug.value) : null,
  )

  // Forward the entry's notes ref — when the active entry changes (space switch)
  // all downstream computed values re-evaluate against the new space's data.
  const notes = computed<PostLight[]>(() => activeEntry.value?.notes.value ?? [])
  const slugs = computed(() => new Set(notes.value.map(n => n.slug)))

  async function refresh(force = false): Promise<void> {
    const slug = spaceSlug.value
    if (!slug) return
    const entry = getOrCreateEntry(slug)
    if (!force && Date.now() - entry.fetchedAt < REFETCH_MS && entry.notes.value.length > 0) return
    loading.value = true
    error.value = null
    try {
      const fresh = await listPostsLight(slug)
      entry.fetchedAt = Date.now()
      entry.notes.value = fresh
    } catch (e: unknown) {
      error.value = e instanceof Error ? e.message : 'Could not load notes. Reload the page to try again.'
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
// Excluded from production bundles via the env check.
export const __resetSpaceNotesCacheForTests = import.meta.env.MODE === 'test'
  ? () => { caches.clear() }
  : undefined as never
