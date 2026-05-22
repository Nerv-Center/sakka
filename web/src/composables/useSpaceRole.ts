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
      error.value = e instanceof Error ? e.message : 'Failed to load space permission'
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
