import { ref, computed } from 'vue'

/**
 * Generic dirty-tracking via shallow snapshot comparison.
 *
 * Call `takeSnapshot()` after loading data and after each successful save.
 * `isDirty` is reactive and true whenever the current values differ from
 * the last snapshot.
 *
 * Uses shallow comparison instead of JSON.stringify to avoid serializing
 * the entire form state on every reactivity tick (hot path during editing).
 */
export function useFormSnapshot(getValues: () => unknown[]) {
  const snapshot = ref<unknown[]>([])
  let hasSnapshot = false

  function takeSnapshot() {
    snapshot.value = getValues().map(cloneShallow)
    hasSnapshot = true
  }

  const isDirty = computed(() => {
    if (!hasSnapshot) return false
    const current = getValues()
    const snapped = snapshot.value
    if (current.length !== snapped.length) return true
    for (let i = 0; i < current.length; i++) {
      if (!shallowEqual(current[i], snapped[i])) return true
    }
    return false
  })

  return { isDirty, takeSnapshot }
}

/** Shallow clone: arrays are copied (one level), primitives passed through. */
function cloneShallow(v: unknown): unknown {
  if (Array.isArray(v)) return [...v]
  return v
}

/** Shallow equality: handles primitives and flat arrays (e.g. tags). */
function shallowEqual(a: unknown, b: unknown): boolean {
  if (a === b) return true
  if (Array.isArray(a) && Array.isArray(b)) {
    if (a.length !== b.length) return false
    for (let i = 0; i < a.length; i++) {
      if (a[i] !== b[i]) return false
    }
    return true
  }
  return false
}
