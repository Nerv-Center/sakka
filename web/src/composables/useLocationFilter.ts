import { ref, computed, watch, type Ref, type ComputedRef } from 'vue'

/**
 * Headless composable for space + category filtering with cascading reset.
 *
 * Derives unique options from item data. Selecting a space resets categories.
 * Wire `space` to a single SearchSelect, `categories` to a multi SearchSelect.
 */
export function useLocationFilter<T>(
  items: Ref<T[]> | ComputedRef<T[]>,
  getSpace: (item: T) => string,
  getCategory: (item: T) => string,
) {
  const space = ref('')
  const categories = ref<string[]>([])

  watch(space, () => { categories.value = [] })

  const spaceOptions = computed(() => {
    const unique = [...new Set(items.value.map(getSpace))].sort()
    return unique.map(s => ({ name: s, slug: s }))
  })

  const categoryOptions = computed(() => {
    if (!space.value) return []
    const unique = [...new Set(
      items.value
        .filter(item => getSpace(item) === space.value)
        .map(getCategory),
    )].sort()
    return unique.map(c => ({ name: c, slug: c }))
  })

  function matches(item: T): boolean {
    if (space.value && getSpace(item) !== space.value) return false
    if (categories.value.length > 0 && !categories.value.includes(getCategory(item))) return false
    return true
  }

  const active = computed(() => !!space.value || categories.value.length > 0)

  function clear() {
    space.value = ''
    categories.value = []
  }

  return { space, categories, spaceOptions, categoryOptions, matches, active, clear }
}
