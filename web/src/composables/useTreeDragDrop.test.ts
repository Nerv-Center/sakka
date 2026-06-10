import { describe, it, expect, vi, beforeEach, type Mock } from 'vitest'
import { ref, type Ref } from 'vue'
import { useTreeDragDrop, type DragKey } from './useTreeDragDrop'
import type { PostLight } from '@/api/types'

function makePost(slug: string, category = 'general', parent: [string, string] | null = null): PostLight {
  return {
    slug,
    title: slug,
    category_slug: category,
    updated_at: 0,
    tags: [],
    parent_category: parent?.[0] ?? null,
    parent_slug:     parent?.[1] ?? null,
  }
}

function makeDragEvent(): DragEvent {
  const e = new Event('drag') as DragEvent
  // jsdom doesn't populate dataTransfer; mock the bits the composable uses.
  Object.defineProperty(e, 'dataTransfer', {
    value: { effectAllowed: '', dropEffect: '', setData: vi.fn(), getData: vi.fn() },
    writable: false,
  })
  e.preventDefault = vi.fn()
  return e
}

describe('useTreeDragDrop', () => {
  let notes: Ref<PostLight[]>
  let applyReparent: Mock<(target: DragKey | null, dragged: DragKey) => Promise<void>>

  beforeEach(() => {
    notes = ref<PostLight[]>([])
    applyReparent = vi.fn(async () => {})
  })

  it('onDragStart sets dragSource and seeds dataTransfer', () => {
    const post = makePost('alpha')
    const dd = useTreeDragDrop(notes, applyReparent)
    const e = makeDragEvent()

    dd.onDragStart(e, post)

    expect(dd.dragSource.value).toEqual({ category: 'general', slug: 'alpha' })
    expect(e.dataTransfer!.effectAllowed).toBe('move')
    expect(e.dataTransfer!.setData).toHaveBeenCalledWith(
      'text/plain',
      JSON.stringify({ category: 'general', slug: 'alpha' }),
    )
  })

  it('onDragOver on self sets dropEffect=none and skips preventDefault', () => {
    const post = makePost('alpha')
    const dd = useTreeDragDrop(notes, applyReparent)
    dd.onDragStart(makeDragEvent(), post)

    const e = makeDragEvent()
    dd.onDragOver(e, { category: 'general', slug: 'alpha' })

    expect(e.dataTransfer!.dropEffect).toBe('none')
    expect(e.preventDefault).not.toHaveBeenCalled()
    expect(dd.hoverTarget.value).toBeNull()
  })

  it('onDragOver on another node calls preventDefault + sets hoverTarget', () => {
    const dd = useTreeDragDrop(notes, applyReparent)
    dd.onDragStart(makeDragEvent(), makePost('alpha'))

    const e = makeDragEvent()
    dd.onDragOver(e, { category: 'general', slug: 'beta' })

    expect(e.preventDefault).toHaveBeenCalled()
    expect(e.dataTransfer!.dropEffect).toBe('move')
    expect(dd.hoverTarget.value).toEqual({ category: 'general', slug: 'beta' })
  })

  it('onDragOver on "top-level" sets hoverTarget to the sentinel', () => {
    const dd = useTreeDragDrop(notes, applyReparent)
    dd.onDragStart(makeDragEvent(), makePost('alpha'))

    const e = makeDragEvent()
    dd.onDragOver(e, 'top-level')

    expect(e.preventDefault).toHaveBeenCalled()
    expect(dd.hoverTarget.value).toBe('top-level')
  })

  it('onDragLeave clears hoverTarget when leaving the active target', () => {
    const dd = useTreeDragDrop(notes, applyReparent)
    dd.onDragStart(makeDragEvent(), makePost('alpha'))
    dd.onDragOver(makeDragEvent(), { category: 'general', slug: 'beta' })

    dd.onDragLeave({ category: 'general', slug: 'beta' })
    expect(dd.hoverTarget.value).toBeNull()
  })

  it('onDragLeave from a non-active target does not clear hoverTarget', () => {
    const dd = useTreeDragDrop(notes, applyReparent)
    dd.onDragStart(makeDragEvent(), makePost('alpha'))
    dd.onDragOver(makeDragEvent(), { category: 'general', slug: 'beta' })

    dd.onDragLeave({ category: 'general', slug: 'gamma' })
    expect(dd.hoverTarget.value).toEqual({ category: 'general', slug: 'beta' })
  })

  it('onDrop calls applyReparent with the right args and clears state', async () => {
    const dd = useTreeDragDrop(notes, applyReparent)
    dd.onDragStart(makeDragEvent(), makePost('alpha'))

    await dd.onDrop(makeDragEvent(), { category: 'general', slug: 'beta' })

    expect(applyReparent).toHaveBeenCalledWith(
      { category: 'general', slug: 'beta' },
      { category: 'general', slug: 'alpha' },
    )
    expect(dd.dragSource.value).toBeNull()
    expect(dd.hoverTarget.value).toBeNull()
  })

  it('onDrop on "top-level" calls applyReparent with null target', async () => {
    const dd = useTreeDragDrop(notes, applyReparent)
    dd.onDragStart(makeDragEvent(), makePost('alpha'))

    await dd.onDrop(makeDragEvent(), 'top-level')

    expect(applyReparent).toHaveBeenCalledWith(
      null,
      { category: 'general', slug: 'alpha' },
    )
  })

  it('onDrop on self is a noop (applyReparent not called)', async () => {
    const dd = useTreeDragDrop(notes, applyReparent)
    dd.onDragStart(makeDragEvent(), makePost('alpha'))

    await dd.onDrop(makeDragEvent(), { category: 'general', slug: 'alpha' })

    expect(applyReparent).not.toHaveBeenCalled()
    expect(dd.dragSource.value).toBeNull()
  })

  it('onDragEnd clears all state', () => {
    const dd = useTreeDragDrop(notes, applyReparent)
    dd.onDragStart(makeDragEvent(), makePost('alpha'))
    dd.onDragOver(makeDragEvent(), { category: 'general', slug: 'beta' })

    dd.onDragEnd()

    expect(dd.dragSource.value).toBeNull()
    expect(dd.hoverTarget.value).toBeNull()
  })
})
