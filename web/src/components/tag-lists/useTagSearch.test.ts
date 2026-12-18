import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h } from 'vue'
import { flushPromises, mount } from '@vue/test-utils'
import * as api from '@/api/tag-lists'
import { useTagSearch } from './useTagSearch'

vi.mock('@/api/tag-lists')

const tag = (id: number, name: string) => ({ id, kind: 1, name, canonical: name, aliases: [], implies: [], media_items: 0 })

function mountSearch(kind?: number) {
  let search!: ReturnType<typeof useTagSearch>
  const wrapper = mount(defineComponent({ setup() { search = useTagSearch(null, 7, kind); return () => h('div') } }))
  return { wrapper, search }
}

beforeEach(() => { vi.resetAllMocks(); vi.useFakeTimers() })
afterEach(() => vi.useRealTimers())

describe('useTagSearch', () => {
  it('sends typed text after a pause, once, and the empty text at once', async () => {
    vi.mocked(api.searchTags).mockResolvedValue({ tags: [tag(1, 'cat')], total: 1 } as never)
    const { search } = mountSearch()
    search.search('')
    expect(api.searchTags).toHaveBeenLastCalledWith(null, 7, { q: '', limit: 20 })
    search.search('c'); search.search('ca')
    await vi.advanceTimersByTimeAsync(200)
    expect(api.searchTags).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(100)
    expect(api.searchTags).toHaveBeenCalledTimes(2)
    expect(api.searchTags).toHaveBeenLastCalledWith(null, 7, { q: 'ca', limit: 20 })
  })

  it('asks only for tags of the given kind', async () => {
    vi.mocked(api.searchTags).mockResolvedValue({ tags: [], total: 0 } as never)
    const { search } = mountSearch(4)
    search.search('')
    expect(api.searchTags).toHaveBeenLastCalledWith(null, 7, { q: '', limit: 20, kind: 4 })
  })

  it('drops the answer of an older query', async () => {
    const answers: Array<(value: unknown) => void> = []
    vi.mocked(api.searchTags).mockImplementation(() => new Promise(resolve => { answers.push(resolve) }) as never)
    const { search } = mountSearch()
    search.search('')
    search.search('')
    answers[1]!({ tags: [tag(2, 'new')], total: 1 })
    await flushPromises()
    answers[0]!({ tags: [tag(1, 'old')], total: 1 })
    await flushPromises()
    expect(search.results.value.map(t => t.name)).toEqual(['new'])
  })

  it('is pending, with no results, from the call until the answer', async () => {
    vi.mocked(api.searchTags).mockResolvedValue({ tags: [tag(1, 'cat')], total: 1 } as never)
    const { search } = mountSearch()
    search.search('')
    await flushPromises()
    expect(search.pending.value).toBe(false)
    search.search('ca')
    expect(search.pending.value).toBe(true)
    expect(search.results.value).toEqual([])
    await vi.advanceTimersByTimeAsync(300)
    expect(search.pending.value).toBe(false)
    expect(search.results.value).toHaveLength(1)
  })

  it('sends nothing after it is unmounted', async () => {
    vi.mocked(api.searchTags).mockResolvedValue({ tags: [], total: 0 } as never)
    const { wrapper, search } = mountSearch()
    search.search('ca')
    wrapper.unmount()
    await vi.advanceTimersByTimeAsync(500)
    expect(api.searchTags).not.toHaveBeenCalled()
  })
})
