import { ref, computed, watch } from 'vue'

/**
 * Generic checkbox-selection composable for any list of items.
 * @param items  Reactive getter returning the visible/sortable item list
 * @param getKey Stable string key for each item
 */
export function useSelection<T>(items: () => T[], getKey: (item: T) => string) {
  const selected = ref(new Set<string>())

  const allSelected = computed(
    () => items().length > 0 && items().every(i => selected.value.has(getKey(i))),
  )

  // Remove stale keys when the item list shrinks (after delete / move / filter)
  watch(items, newItems => {
    const validKeys = new Set(newItems.map(getKey))
    const cleaned = new Set([...selected.value].filter(k => validKeys.has(k)))
    if (cleaned.size !== selected.value.size) selected.value = cleaned
  })

  function toggleSelectAll() {
    selected.value = allSelected.value ? new Set() : new Set(items().map(getKey))
  }

  function toggleSelect(item: T) {
    const key = getKey(item)
    const next = new Set(selected.value)
    if (next.has(key)) next.delete(key)
    else next.add(key)
    selected.value = next
  }

  function clearSelection() {
    selected.value = new Set()
  }

  return { selected, allSelected, toggleSelectAll, toggleSelect, clearSelection }
}
