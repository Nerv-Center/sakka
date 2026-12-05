import { ref, computed, watch, unref, type Ref, type ComputedRef } from 'vue'
import i18n from '@/i18n'

type Named = { name: string; slug: string }

/** Sorts names in the UI language, as the space rail orders them; the slug breaks ties. */
function sortByName(options: Named[]): Named[] {
  const collator = new Intl.Collator(unref(i18n.global.locale), { sensitivity: 'base', numeric: true })
  return options.sort((a, b) => collator.compare(a.name, b.name) || (a.slug < b.slug ? -1 : a.slug > b.slug ? 1 : 0))
}

/**
 * Headless composable for space + category filtering with cascading reset.
 *
 * Derives unique options from item data. Selecting a space resets categories.
 * Wire `space` to a single SearchSelect, `categories` to a multi SearchSelect.
 * Optional `labels` give options a display name and sort them by it; slugs
 * stay the option value and the filter still matches slugs.
 */
export function useLocationFilter<T>(
  items: Ref<T[]> | ComputedRef<T[]>,
  getSpace: (item: T) => string,
  getCategory: (item: T) => string,
  labels?: {
    space?: (slug: string) => string
    category?: (space: string, slug: string) => string
  },
) {
  const space = ref('')
  const categories = ref<string[]>([])

  watch(space, () => { categories.value = [] })

  const spaceOptions = computed(() => {
    const unique = [...new Set(items.value.map(getSpace))]
    return sortByName(unique.map(s => ({ name: labels?.space?.(s) ?? s, slug: s })))
  })

  const categoryOptions = computed(() => {
    if (!space.value) return []
    const unique = [...new Set(
      items.value
        .filter(item => getSpace(item) === space.value)
        .map(getCategory),
    )]
    return sortByName(unique.map(c => ({ name: labels?.category?.(space.value, c) ?? c, slug: c })))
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
