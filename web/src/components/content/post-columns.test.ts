import { afterEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { usePostColumns } from './post-columns'
afterEach(() => vi.unstubAllGlobals())
describe('post column preferences', () => {
  it('validates saved columns and retains Title', () => {
    vi.stubGlobal('localStorage', { getItem: () => '["unknown", "date"]' })
    expect(usePostColumns().value).toEqual(['title', 'date'])
  })
  it('uses defaults and remains editable when browser storage is unavailable', async () => {
    vi.stubGlobal('localStorage', { getItem: () => { throw new Error('denied') }, setItem: () => { throw new Error('denied') } })
    const columns = usePostColumns()
    expect(columns.value).not.toContain('date')
    columns.value = ['title', 'date']
    await nextTick()
    expect(columns.value).toEqual(['title', 'date'])
  })
})
