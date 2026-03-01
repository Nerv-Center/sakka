import { ref, computed } from 'vue'

/**
 * Generic dirty-tracking via JSON snapshot.
 *
 * Call `takeSnapshot()` after loading data and after each successful save.
 * `isDirty` is reactive and true whenever the current values differ from
 * the last snapshot.
 */
export function useFormSnapshot(getValues: () => unknown[]) {
  const snapshot = ref('')

  function takeSnapshot() {
    snapshot.value = JSON.stringify(getValues())
  }

  const isDirty = computed(() => {
    if (!snapshot.value) return false
    return JSON.stringify(getValues()) !== snapshot.value
  })

  return { isDirty, takeSnapshot }
}
