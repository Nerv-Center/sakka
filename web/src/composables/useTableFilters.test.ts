import { describe, it, expect } from 'vitest'
import { ref } from 'vue'
import { useTableFilters } from './useTableFilters'

interface Row { id: number; name: string; role: string; createdAt: string }

const rows = ref<Row[]>([
  { id: 1, name: 'alice', role: 'admin',  createdAt: '2026-04-01' },
  { id: 2, name: 'bob',   role: 'editor', createdAt: '2026-04-05' },
  { id: 3, name: 'carol', role: 'admin',  createdAt: '2026-04-08' },
])

describe('useTableFilters', () => {
  it('returns all rows when no filters are active', () => {
    const { filtered, activeCount } = useTableFilters(rows, [])
    expect(filtered.value).toHaveLength(3)
    expect(activeCount.value).toBe(0)
  })

  it('applies a single filter predicate', () => {
    const { filtered, activeCount } = useTableFilters<Row>(rows, [
      { key: 'role', value: ref('admin'), predicate: (r, v) => !v || r.role === v },
    ])
    expect(filtered.value).toHaveLength(2)
    expect(filtered.value.map(r => r.name)).toEqual(['alice', 'carol'])
    expect(activeCount.value).toBe(1)
  })

  it('chains multiple filter predicates (AND logic)', () => {
    const { filtered } = useTableFilters<Row>(rows, [
      { key: 'role', value: ref('admin'), predicate: (r, v) => !v || r.role === v },
      { key: 'name', value: ref('carol'), predicate: (r, v) => !v || r.name === v },
    ])
    expect(filtered.value).toHaveLength(1)
    expect(filtered.value[0]!.name).toBe('carol')
  })

  it('counts only filters with truthy values as active', () => {
    const { activeCount } = useTableFilters<Row>(rows, [
      { key: 'role', value: ref('admin'), predicate: (r, v) => !v || r.role === v },
      { key: 'name', value: ref(''),      predicate: (r, v) => !v || r.name === v },
    ])
    expect(activeCount.value).toBe(1)
  })

  it('reacts to filter value changes', () => {
    const roleFilter = ref('')
    const { filtered, activeCount } = useTableFilters<Row>(rows, [
      { key: 'role', value: roleFilter, predicate: (r, v) => !v || r.role === v },
    ])
    expect(filtered.value).toHaveLength(3)
    roleFilter.value = 'editor'
    expect(filtered.value).toHaveLength(1)
    expect(filtered.value[0]!.name).toBe('bob')
    expect(activeCount.value).toBe(1)
  })

  it('reacts to source row changes', () => {
    const source = ref<Row[]>([...rows.value])
    const { filtered } = useTableFilters<Row>(source, [])
    expect(filtered.value).toHaveLength(3)
    source.value = [source.value[0]!]
    expect(filtered.value).toHaveLength(1)
  })

  it('provides a clear() that resets all filter refs to their empty state', () => {
    const roleFilter = ref('admin')
    const nameFilter = ref('alice')
    const { clear, activeCount } = useTableFilters<Row>(rows, [
      { key: 'role', value: roleFilter, predicate: (r, v) => !v || r.role === v },
      { key: 'name', value: nameFilter, predicate: (r, v) => !v || r.name === v },
    ])
    expect(activeCount.value).toBe(2)
    clear()
    expect(roleFilter.value).toBe('')
    expect(nameFilter.value).toBe('')
    expect(activeCount.value).toBe(0)
  })
})
