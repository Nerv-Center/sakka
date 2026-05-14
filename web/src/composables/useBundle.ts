import { computed } from 'vue'
import { useRoute } from 'vue-router'
import type { BundleId } from '@/atom-types'
import { bundles } from '@/bundles'

const KNOWN_BUNDLES: Set<string> = new Set(['admin', 'editor', 'mod'])

/**
 * Pure helper for tests — extracts the active bundle from a route's meta.
 * Falls back to 'admin' when missing or unrecognized.
 */
export function resolveBundleFromMeta(meta: Record<string, any> | undefined): BundleId {
  const id = meta?.bundle
  if (typeof id === 'string' && KNOWN_BUNDLES.has(id)) {
    return id as BundleId
  }
  return 'admin'
}

/**
 * Composable for accessing the currently active bundle.
 * Reads from the route's meta — set by `buildBundleRoutes`.
 */
export function useBundle() {
  const route = useRoute()

  const activeBundleId = computed(() => resolveBundleFromMeta(route.meta as Record<string, any>))
  const activeBundle = computed(() => bundles[activeBundleId.value])

  return { activeBundleId, activeBundle }
}
