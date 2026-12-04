import { describe, it, expect } from 'vitest'
import { ref } from 'vue'
import fc from 'fast-check'
import { useTableFilter, useTableSort, useTablePagination } from './useDataTable'

describe('useTableFilter', () => {
  it('returns all rows when search is empty', () => {
    const rows = ref([{ name: 'Alice', tag: 'admin' }, { name: 'Bob', tag: 'user' }])
    const { search, filtered } = useTableFilter(rows, ['name', 'tag'])
    search.value = ''
    expect(filtered.value).toHaveLength(2)
  })

  it('filters by substring match', () => {
    const rows = ref([{ name: 'Alice', tag: 'admin' }, { name: 'Bob', tag: 'user' }])
    const { search, filtered } = useTableFilter(rows, ['name'])
    search.value = 'ali'
    expect(filtered.value).toHaveLength(1)
    expect(filtered.value[0]!.name).toBe('Alice')
  })

  it('matches across multiple fields', () => {
    const rows = ref([{ name: 'Alice', tag: 'admin' }, { name: 'Bob', tag: 'admin' }])
    const { search, filtered } = useTableFilter(rows, ['name', 'tag'])
    search.value = 'admin'
    expect(filtered.value).toHaveLength(2)
  })

  it('handles null/undefined field values', () => {
    const rows = ref([{ name: 'Alice', tag: null as unknown as string }])
    const { search, filtered } = useTableFilter(rows, ['name', 'tag'])
    search.value = 'alice'
    expect(filtered.value).toHaveLength(1)
  })

  // ── Property tests ──────────────────────────────────────────────

  it('prop: never throws on arbitrary query', () => {
    fc.assert(fc.property(fc.string(), (q) => {
      const rows = ref([{ name: 'Test', tag: 'a' }])
      const { search, filtered } = useTableFilter(rows, ['name', 'tag'])
      search.value = q
      // Access computed — must not throw
      expect(Array.isArray(filtered.value)).toBe(true)
    }))
  })

  it('prop: filtered is always a subset of rows', () => {
    fc.assert(fc.property(
      fc.array(fc.record({ name: fc.string(), tag: fc.string() }), { minLength: 0, maxLength: 20 }),
      fc.string(),
      (data, q) => {
        const rows = ref(data)
        const { search, filtered } = useTableFilter(rows, ['name', 'tag'])
        search.value = q
        expect(filtered.value.length).toBeLessThanOrEqual(rows.value.length)
        for (const r of filtered.value) {
          expect(rows.value).toContain(r)
        }
      },
    ))
  })

  it('prop: empty query returns all rows', () => {
    fc.assert(fc.property(
      fc.array(fc.record({ name: fc.string(), tag: fc.string() }), { minLength: 0, maxLength: 20 }),
      (data) => {
        const rows = ref(data)
        const { search, filtered } = useTableFilter(rows, ['name', 'tag'])
        search.value = ''
        expect(filtered.value).toHaveLength(rows.value.length)
      },
    ))
  })

  it('prop: search is case-insensitive', () => {
    fc.assert(fc.property(
      fc.stringMatching(/^[a-zA-Z]{1,10}$/),
      (name) => {
        const rows = ref([{ name, tag: '' }])
        const { search, filtered } = useTableFilter(rows, ['name'])
        search.value = name.toUpperCase()
        expect(filtered.value).toHaveLength(1)
        search.value = name.toLowerCase()
        expect(filtered.value).toHaveLength(1)
      },
    ))
  })
})

describe('useTableSort', () => {
  it('sorts strings ascending', () => {
    const rows = ref([{ name: 'Charlie' }, { name: 'Alice' }, { name: 'Bob' }])
    const { toggleSort, sorted } = useTableSort(rows)
    toggleSort('name')
    expect(sorted.value.map(r => r.name)).toEqual(['Alice', 'Bob', 'Charlie'])
  })

  it('sorts strings descending on double toggle', () => {
    const rows = ref([{ name: 'Alice' }, { name: 'Charlie' }, { name: 'Bob' }])
    const { toggleSort, sorted } = useTableSort(rows)
    toggleSort('name')
    toggleSort('name')
    expect(sorted.value.map(r => r.name)).toEqual(['Charlie', 'Bob', 'Alice'])
  })

  it('prop: sorted output has same length as input', () => {
    fc.assert(fc.property(
      fc.array(fc.record({ val: fc.string() }), { minLength: 0, maxLength: 30 }),
      (data) => {
        const rows = ref(data)
        const { toggleSort, sorted } = useTableSort(rows)
        toggleSort('val')
        expect(sorted.value).toHaveLength(data.length)
      },
    ))
  })

  it('prop: sorting is stable — same elements present', () => {
    fc.assert(fc.property(
      fc.array(fc.record({ val: fc.integer() }), { minLength: 0, maxLength: 30 }),
      (data) => {
        const rows = ref(data)
        const { toggleSort, sorted } = useTableSort(rows)
        toggleSort('val')
        const sortedVals = sorted.value.map(r => r.val).sort()
        const inputVals = [...data.map(r => r.val)].sort()
        expect(sortedVals).toEqual(inputVals)
      },
    ))
  })

  it('prop: ascending sort produces non-decreasing order', () => {
    fc.assert(fc.property(
      fc.array(fc.record({ val: fc.integer() }), { minLength: 2, maxLength: 30 }),
      (data) => {
        const rows = ref(data)
        const { toggleSort, sorted } = useTableSort(rows)
        toggleSort('val')
        for (let i = 1; i < sorted.value.length; i++) {
          expect(sorted.value[i]!.val).toBeGreaterThanOrEqual(sorted.value[i - 1]!.val)
        }
      },
    ))
  })
})

describe('useTablePagination', () => {
  it('moves back into range when removing rows leaves the current page empty', () => {
    const rows = ref(Array.from({ length: 26 }, (_, i) => i))
    const pager = useTablePagination(rows, 25)
    pager.goToPage(1)
    expect(pager.paged.value).toEqual([25])
    rows.value = rows.value.slice(0, 25)
    expect(pager.page.value).toBe(0)
    expect(pager.paged.value).toHaveLength(25)
  })
})
