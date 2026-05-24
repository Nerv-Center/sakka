import { ref, type Ref } from 'vue'
import type { PostLight } from '@/api/types'

export interface DragKey { category: string; slug: string }
export type HoverTarget = DragKey | 'top-level' | null

/**
 * Drag-and-drop state + handlers for the wiki tree reparenting flow.
 *
 * Owns two reactive refs (`dragSource`, `hoverTarget`) and exposes the
 * six event handlers needed by TreeNode and the top-level drop zone.
 *
 * `applyReparent` is the caller-supplied orchestrator that does the
 * optimistic mutation + PATCH + revert.
 */
export function useTreeDragDrop(
  _notes: Ref<PostLight[]>,
  applyReparent: (target: DragKey | null, dragged: DragKey) => Promise<void>,
) {
  const dragSource = ref<DragKey | null>(null)
  const hoverTarget = ref<HoverTarget>(null)

  function isSameKey(a: DragKey, b: DragKey): boolean {
    return a.category === b.category && a.slug === b.slug
  }

  function onDragStart(e: DragEvent, post: PostLight) {
    dragSource.value = { category: post.category_slug, slug: post.slug }
    e.dataTransfer!.effectAllowed = 'move'
    e.dataTransfer!.setData('text/plain', JSON.stringify(dragSource.value))
  }

  function onDragOver(e: DragEvent, target: DragKey | 'top-level') {
    if (!dragSource.value) return
    if (target !== 'top-level' && isSameKey(target, dragSource.value)) {
      e.dataTransfer!.dropEffect = 'none'
      return
    }
    e.preventDefault()
    e.dataTransfer!.dropEffect = 'move'
    hoverTarget.value = target
  }

  function onDragLeave(target: DragKey | 'top-level') {
    const cur = hoverTarget.value
    if (cur === target) { hoverTarget.value = null; return }
    if (typeof cur === 'object' && cur !== null &&
        typeof target === 'object' &&
        isSameKey(cur, target)) {
      hoverTarget.value = null
    }
  }

  async function onDrop(e: DragEvent, target: DragKey | 'top-level') {
    e.preventDefault()
    const dragged = dragSource.value
    dragSource.value = null
    hoverTarget.value = null
    if (!dragged) return
    if (target !== 'top-level' && isSameKey(target, dragged)) return
    await applyReparent(target === 'top-level' ? null : target, dragged)
  }

  function onDragEnd() {
    dragSource.value = null
    hoverTarget.value = null
  }

  return {
    dragSource, hoverTarget,
    onDragStart, onDragOver, onDragLeave, onDrop, onDragEnd,
  }
}
