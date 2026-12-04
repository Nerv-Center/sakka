import { ref, computed, watch, type Ref, type ComputedRef } from 'vue'

// === Sorting ===

export type SortDirection = 'asc' | 'desc' | null

export interface SortState {
  column: string | null
  direction: SortDirection
}

export function useTableSort<T>(
  rows: Ref<T[]>,
  defaultSort?: { column: string; direction: SortDirection },
) {
  const sort = ref<SortState>(defaultSort ?? { column: null, direction: null })

  function toggleSort(column: string) {
    if (sort.value.column === column) {
      sort.value = {
        column,
        direction: sort.value.direction === 'asc' ? 'desc'
          : sort.value.direction === 'desc' ? null : 'asc',
      }
    } else {
      sort.value = { column, direction: 'asc' }
    }
  }

  const sorted = computed(() => {
    const { column, direction } = sort.value
    if (!column || !direction) return rows.value

    return [...rows.value].sort((a, b) => {
      const va = (a as Record<string, unknown>)[column]
      const vb = (b as Record<string, unknown>)[column]
      let cmp: number
      if (typeof va === 'string' && typeof vb === 'string') {
        cmp = va.localeCompare(vb)
      } else if (typeof va === 'number' && typeof vb === 'number') {
        cmp = va - vb
      } else {
        cmp = String(va ?? '').localeCompare(String(vb ?? ''))
      }
      return direction === 'desc' ? -cmp : cmp
    })
  })

  return { sort, toggleSort, sorted }
}

// === Filtering ===

export function useTableFilter<T>(
  rows: Ref<T[]> | ComputedRef<T[]>,
  searchFields: string[],
) {
  const search = ref('')

  const filtered = computed(() => {
    const q = search.value.toLowerCase().trim()
    if (!q) return rows.value

    return rows.value.filter(row => {
      const r = row as Record<string, unknown>
      return searchFields.some(field => {
        const val = r[field]
        if (val == null) return false
        return String(val).toLowerCase().includes(q)
      })
    })
  })

  return { search, filtered }
}

// === Selection ===

export function useTableSelection<T>(
  rows: Ref<T[]> | ComputedRef<T[]>,
  keyFn: (row: T) => string,
) {
  const selected = ref<Set<string>>(new Set())

  function toggle(row: T) {
    const key = keyFn(row)
    const next = new Set(selected.value)
    if (next.has(key)) next.delete(key)
    else next.add(key)
    selected.value = next
  }

  function toggleAll() {
    if (selected.value.size === rows.value.length) {
      selected.value = new Set()
    } else {
      selected.value = new Set(rows.value.map(keyFn))
    }
  }

  function clear() { selected.value = new Set() }

  function isSelected(row: T) { return selected.value.has(keyFn(row)) }

  const allSelected = computed(() =>
    rows.value.length > 0 && selected.value.size === rows.value.length,
  )

  const someSelected = computed(() =>
    selected.value.size > 0 && selected.value.size < rows.value.length,
  )

  const selectedRows = computed(() =>
    rows.value.filter(r => selected.value.has(keyFn(r))),
  )

  return { selected, toggle, toggleAll, clear, isSelected, allSelected, someSelected, selectedRows }
}

// === Pagination ===

export function useTablePagination<T>(
  rows: Ref<T[]> | ComputedRef<T[]>,
  defaultPageSize = 25,
) {
  const page = ref(0)
  const pageSize = ref(defaultPageSize)

  const totalPages = computed(() => Math.max(1, Math.ceil(rows.value.length / pageSize.value)))

  // Removing rows can leave the current page past the end; step back to the last page that exists.
  watch(totalPages, pages => { if (page.value > pages - 1) page.value = pages - 1 }, { flush: 'sync' })

  const paged = computed(() => {
    const start = page.value * pageSize.value
    return rows.value.slice(start, start + pageSize.value)
  })

  function nextPage() { if (page.value < totalPages.value - 1) page.value++ }
  function prevPage() { if (page.value > 0) page.value-- }
  function goToPage(p: number) { page.value = Math.max(0, Math.min(p, totalPages.value - 1)) }

  const hasNext = computed(() => page.value < totalPages.value - 1)
  const hasPrev = computed(() => page.value > 0)

  return { page, pageSize, totalPages, paged, nextPage, prevPage, goToPage, hasNext, hasPrev }
}

// === Column Visibility ===

export interface ColumnDef {
  key: string
  label: string
  sortable?: boolean
  visible?: boolean
}

export function useColumnVisibility(columns: ColumnDef[]) {
  const visibility = ref<Record<string, boolean>>(
    Object.fromEntries(columns.map(c => [c.key, c.visible !== false])),
  )

  function toggle(key: string) {
    visibility.value = { ...visibility.value, [key]: !visibility.value[key] }
  }

  function show(key: string) { visibility.value = { ...visibility.value, [key]: true } }
  function hide(key: string) { visibility.value = { ...visibility.value, [key]: false } }

  const visibleColumns = computed(() =>
    columns.filter(c => visibility.value[c.key]),
  )

  return { visibility, toggle, show, hide, visibleColumns }
}

// === All-in-one convenience ===

export interface DataTableOptions<T> {
  rows: Ref<T[]>
  columns: ColumnDef[]
  keyFn: (row: T) => string
  searchFields?: string[]
  defaultSort?: { column: string; direction: SortDirection }
  pageSize?: number
}

export function useDataTable<T>(opts: DataTableOptions<T>) {
  const { sort, toggleSort, sorted } = useTableSort(opts.rows, opts.defaultSort)
  const { search, filtered } = useTableFilter(sorted, opts.searchFields ?? [])
  const { page, pageSize, totalPages, paged, nextPage, prevPage, goToPage, hasNext, hasPrev } =
    useTablePagination(filtered, opts.pageSize)
  const { selected, toggle, toggleAll, clear, isSelected, allSelected, someSelected, selectedRows } =
    useTableSelection(filtered, opts.keyFn)
  const { visibility, toggle: toggleColumn, visibleColumns } = useColumnVisibility(opts.columns)

  return {
    // Sort
    sort, toggleSort,
    // Filter
    search,
    // Pagination
    page, pageSize, totalPages, paged, nextPage, prevPage, goToPage, hasNext, hasPrev,
    // Selection
    selected, toggle, toggleAll, clear, isSelected, allSelected, someSelected, selectedRows,
    // Columns
    visibility, toggleColumn, visibleColumns,
    // Derived
    filtered,
    rows: paged,
  }
}
