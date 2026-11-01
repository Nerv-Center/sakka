import { ref, computed, watch, type Ref } from 'vue'
import { getMySpacePermission, type MySpacePermission } from '@/api/client'

interface CacheEntry {
  fetchedAt: number
  perm: MySpacePermission
}

const cache = new Map<string, CacheEntry>()
const TTL_MS = 30_000  // refetch after 30 s — stale is mildly wrong, not catastrophic

/**
 * Look up the calling user's per-space role + read/write capabilities.
 *
 * Returns refs that update reactively when `spaceSlug` changes.
 * Results are cached per space with a 30 s TTL so repeated palette opens
 * and component mounts don't generate redundant requests.
 *
 * Used by affordance gates (e.g. "show New Post button if canWrite") so the
 * UI matches what the backend will actually allow without waiting for a 403.
 */
export function useSpaceRole(spaceSlug: Ref<string | null | undefined>) {
  const perm = ref<MySpacePermission | null>(null)
  const loading = ref(false)
  const error = ref<string | null>(null)

  async function refresh(force = false): Promise<void> {
    const slug = spaceSlug.value
    if (!slug) {
      perm.value = null
      return
    }
    const cached = cache.get(slug)
    if (!force && cached && Date.now() - cached.fetchedAt < TTL_MS) {
      perm.value = cached.perm
      return
    }
    loading.value = true
    error.value = null
    try {
      const fresh = await getMySpacePermission(slug)
      cache.set(slug, { fetchedAt: Date.now(), perm: fresh })
      perm.value = fresh
    } catch (e) {
      error.value = e instanceof Error ? e.message : 'Could not load space permission. Reload the page to try again.'
      perm.value = null
    } finally {
      loading.value = false
    }
  }

  watch(() => spaceSlug.value, () => refresh(), { immediate: true })

  return {
    perm,
    loading,
    error,
    role:     computed(() => perm.value?.role ?? null),
    canRead:  computed(() => perm.value?.can_read ?? false),
    canWrite: computed(() => perm.value?.can_write ?? false),
    refresh,
  }
}

/**
 * Batch lookup: return the subset of `slugs` where the caller has write role.
 *
 * Mirrors the cache semantics of `useSpaceRole` — a hit within the TTL
 * window skips the network. Errors (private spaces returning 404, transient
 * network failures) conservatively exclude the slug. Used by affordance
 * gates that need to filter a list of spaces (e.g. "Write a new post"
 * button, NewPostModal's space picker, palette "Today's note in X").
 */
export async function getWritableSpaceSlugs(slugs: string[]): Promise<Set<string>> {
  if (slugs.length === 0) return new Set()
  const writable = new Set<string>()
  const now = Date.now()
  const toFetch: string[] = []

  for (const slug of slugs) {
    const cached = cache.get(slug)
    if (cached && now - cached.fetchedAt < TTL_MS) {
      if (cached.perm.can_write) writable.add(slug)
    } else {
      toFetch.push(slug)
    }
  }

  if (toFetch.length === 0) return writable

  const results = await Promise.allSettled(toFetch.map(s => getMySpacePermission(s)))
  for (let i = 0; i < results.length; i++) {
    const slug = toFetch[i]
    const r = results[i]
    if (!slug || !r) continue
    if (r.status === 'fulfilled') {
      cache.set(slug, { fetchedAt: Date.now(), perm: r.value })
      if (r.value.can_write) writable.add(slug)
    }
  }
  return writable
}

// Clear on logout so the next user doesn't see stale permission data.
if (typeof window !== 'undefined') {
  window.addEventListener('sakka:logout', () => {
    cache.clear()
  })
}

// Test-only reset — mirrors useSpaceNotesCache's pattern.
export const __resetSpaceRoleCacheForTests = import.meta.env.MODE === 'test'
  ? () => { cache.clear() }
  : undefined as never
