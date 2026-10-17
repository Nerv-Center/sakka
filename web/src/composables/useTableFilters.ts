import { computed, type Ref, type ComputedRef } from 'vue'

/**
 * One filter chained into the result.
 * `value` is a ref (usually bound to an OptionSelect v-model).
 * `predicate(row, value)` returns true when the row passes.
 * Predicates must return `true` when `value` is empty/falsy.
 */
export interface TableFilterDef<T, V = string> {
  key: string
  value: Ref<V>
  predicate: (row: T, value: V) => boolean
  /**
   * Optional override for "is this filter active?".
   * Defaults to `Boolean(value.value)`. Use this for non-string values
   * (e.g. a `useDateFilter` where `active` is already a computed).
   */
  isActive?: () => boolean
}

/**
 * Chains page-level filter predicates into one `filtered` computed.
 * Use this instead of hand-rolling a giant `.filter()` in every page.
 */
export function useTableFilters<T, Values extends unknown[] = string[]>(
  rows: Ref<T[]> | ComputedRef<T[]>,
  filters: [...{ [Index in keyof Values]: TableFilterDef<T, Values[Index]> }],
) {
  const filtered = computed(() => {
    return rows.value.filter(row =>
      filters.every(f => f.predicate(row, f.value.value)),
    )
  })

  const activeCount = computed(() => {
    return filters.filter(f =>
      f.isActive ? f.isActive() : Boolean(f.value.value),
    ).length
  })

  function clear() {
    for (const f of filters) {
      const value: Ref<unknown> = f.value
      if (typeof value.value === 'string') {
        value.value = ''
      }
    }
  }

  return { filtered, activeCount, clear }
}
