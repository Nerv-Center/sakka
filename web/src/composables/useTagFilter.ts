import { ref, computed } from 'vue'

/**
 * Headless composable for include/exclude tag filtering.
 *
 * Maintains two lists with a mutual-exclusion invariant: a tag can only
 * appear in `include` OR `exclude`, never both. The `matches()` predicate
 * implements ANY-include AND NO-exclude logic.
 */
export function useTagFilter() {
  const include = ref<string[]>([])
  const exclude = ref<string[]>([])

  const count = computed(() => include.value.length + exclude.value.length)
  const active = computed(() => count.value > 0)

  /** Add tag to include list, removing from exclude if present. */
  function toggleInclude(tag: string) {
    if (include.value.includes(tag)) {
      include.value = include.value.filter(t => t !== tag)
    } else {
      exclude.value = exclude.value.filter(t => t !== tag)
      include.value = [...include.value, tag]
    }
  }

  /** Add tag to exclude list, removing from include if present. */
  function toggleExclude(tag: string) {
    if (exclude.value.includes(tag)) {
      exclude.value = exclude.value.filter(t => t !== tag)
    } else {
      include.value = include.value.filter(t => t !== tag)
      exclude.value = [...exclude.value, tag]
    }
  }

  function removeInclude(tag: string) {
    include.value = include.value.filter(t => t !== tag)
  }

  function removeExclude(tag: string) {
    exclude.value = exclude.value.filter(t => t !== tag)
  }

  /** Test whether an item's tags pass the filter. */
  function matches(tags: string[]): boolean {
    if (include.value.length > 0 && !tags.some(t => include.value.includes(t))) return false
    if (exclude.value.length > 0 && tags.some(t => exclude.value.includes(t))) return false
    return true
  }

  function clear() {
    include.value = []
    exclude.value = []
  }

  return { include, exclude, count, active, toggleInclude, toggleExclude, removeInclude, removeExclude, matches, clear }
}
