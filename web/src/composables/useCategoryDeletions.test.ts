import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { effectScope } from 'vue'
import type { CategoryDeletion } from '@/api/generated'
import { listCategoryDeletions, stopCategoryDeletion } from '@/api/client'
import { useCategoryDeletions } from './useCategoryDeletions'

vi.mock('@/api/client', () => ({
  listCategoryDeletions: vi.fn(), stopCategoryDeletion: vi.fn(), resumeCategoryDeletion: vi.fn(), keepCategory: vi.fn(),
}))

const deletion = (state: string, fields: Partial<CategoryDeletion> = {}): CategoryDeletion => ({
  id: 1, space: 'notes', category: 'travel', state, phase: 'posts', acting_name: 'Mira', started_at: 0,
  moved_to_general: 0, moved_to_target: 0, remaining: 5, ...fields,
})

const scopes: ReturnType<typeof effectScope>[] = []
function setup() {
  const onFinished = vi.fn(), scope = effectScope()
  scopes.push(scope)
  return { onFinished, scope, api: scope.run(() => useCategoryDeletions('notes', onFinished))! }
}

beforeEach(() => { vi.resetAllMocks(); vi.useFakeTimers() })
afterEach(() => { scopes.splice(0).forEach(s => s.stop()); vi.useRealTimers() })

describe('useCategoryDeletions', () => {
  it('polls every two seconds while a delete runs and stops after', async () => {
    vi.mocked(listCategoryDeletions)
      .mockResolvedValueOnce([deletion('running')])
      .mockResolvedValueOnce([deletion('running', { remaining: 2 })])
      .mockResolvedValue([deletion('finished', { remaining: 0 })])
    const { api } = setup()
    await api.load()
    expect(api.forCategory('travel')?.remaining).toBe(5)
    await vi.advanceTimersByTimeAsync(1999)
    expect(listCategoryDeletions).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(1)
    expect(api.forCategory('travel')?.remaining).toBe(2)
    await vi.advanceTimersByTimeAsync(2000)
    expect(listCategoryDeletions).toHaveBeenCalledTimes(3)
    expect(api.forCategory('travel')).toBeUndefined()
    await vi.advanceTimersByTimeAsync(10000)
    expect(listCategoryDeletions).toHaveBeenCalledTimes(3)
  })

  it('keeps polling after a failed request and stops when the page goes away', async () => {
    vi.mocked(listCategoryDeletions)
      .mockResolvedValueOnce([deletion('running')])
      .mockRejectedValueOnce(new Error('offline'))
      .mockResolvedValue([deletion('running')])
    const { api, scope } = setup()
    await api.load()
    await vi.advanceTimersByTimeAsync(4000)
    expect(listCategoryDeletions).toHaveBeenCalledTimes(3)
    scope.stop()
    await vi.advanceTimersByTimeAsync(10000)
    expect(listCategoryDeletions).toHaveBeenCalledTimes(3)
  })

  it('ignores a completion received after leaving the space', async () => {
    vi.mocked(listCategoryDeletions).mockResolvedValue([deletion('finished', { remaining: 0 })])
    const { api, scope, onFinished } = setup()
    api.add(deletion('running'))
    const pending = api.load()
    scope.stop()
    await pending
    expect(onFinished).not.toHaveBeenCalled()
  })

  it('polls a delete added from the delete request', async () => {
    vi.mocked(listCategoryDeletions).mockResolvedValue([deletion('running')])
    const { api } = setup()
    api.add(deletion('running'))
    expect(api.forCategory('travel')).toBeDefined()
    await vi.advanceTimersByTimeAsync(2000)
    expect(listCategoryDeletions).toHaveBeenCalledTimes(1)
  })

  it('ignores a list requested before a newer action', async () => {
    let answer!: (list: CategoryDeletion[]) => void
    vi.mocked(listCategoryDeletions).mockImplementationOnce(() => new Promise(resolve => { answer = resolve }))
    vi.mocked(stopCategoryDeletion).mockResolvedValue(deletion('stopped'))
    const { api } = setup()
    api.add(deletion('running'))
    await vi.advanceTimersByTimeAsync(2000)
    await api.stop('travel')
    answer([deletion('running')])
    await vi.advanceTimersByTimeAsync(10000)
    expect(api.forCategory('travel')?.state).toBe('stopped')
    expect(listCategoryDeletions).toHaveBeenCalledTimes(1)
  })

  it('calls onFinished once when a running delete finishes', async () => {
    const done = deletion('finished', { remaining: 0 })
    vi.mocked(listCategoryDeletions).mockResolvedValueOnce([deletion('running')]).mockResolvedValue([done])
    const { api, onFinished } = setup()
    await api.load()
    await vi.advanceTimersByTimeAsync(2000)
    await api.load()
    expect(onFinished).toHaveBeenCalledTimes(1)
    expect(onFinished).toHaveBeenCalledWith(done)
  })

  it('does not call onFinished for a delete it never saw running', async () => {
    vi.mocked(listCategoryDeletions).mockResolvedValue([deletion('finished', { remaining: 0 })])
    const { api, onFinished } = setup()
    await api.load()
    await api.load()
    expect(onFinished).not.toHaveBeenCalled()
  })
})
