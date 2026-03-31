import type { PreviewMode } from '@/components/editor/PreviewPane.vue'

type EmitFn = {
  (e: 'media-click', line: number): void
  (e: 'media-drag', fromLine: number, toLine: number, position: 'before' | 'after'): void
  (e: 'block-drag', fromIndex: number, toIndex: number, position: 'before' | 'after'): void
}

/**
 * Block/media drag-to-reorder logic for the preview pane.
 *
 * Returns all event handlers and mode setup/teardown functions.
 * State is scoped per call via closure — no shared module globals.
 */
export function usePreviewDragReorder(
  getMode: () => PreviewMode,
  getShadowRoot: () => ShadowRoot | null,
  emit: EmitFn,
) {
  let dragFromBlockIndex: number | null = null
  let dragFromMediaLine: number | null = null
  let lastDragOverBlock: HTMLElement | null = null
  let lastDragOverPosition: 'before' | 'after' = 'after'
  let mediaClickTarget: HTMLElement | null = null

  function handleClick(e: Event) {
    if (getMode() !== 'block') return
    const target = (e.target as HTMLElement).closest('[data-media-line]') as HTMLElement | null
    if (!target) return
    e.preventDefault()
    e.stopPropagation()
    const line = parseInt(target.dataset.mediaLine!, 10)
    emit('media-click', line)
  }

  // Media elements inside draggable blocks: use mousedown+mouseup to detect
  // clicks without triggering drag. draggable=true swallows click events when
  // there's any mouse movement.
  function handleMouseDown(e: MouseEvent) {
    if (getMode() !== 'block') return
    const target = (e.target as HTMLElement).closest('[data-media-line]') as HTMLElement | null
    if (target) {
      mediaClickTarget = target
    }
  }

  function handleMouseUp(e: MouseEvent) {
    if (getMode() !== 'block' || !mediaClickTarget) return
    const target = (e.target as HTMLElement).closest('[data-media-line]') as HTMLElement | null
    if (target === mediaClickTarget) {
      e.preventDefault()
      e.stopPropagation()
      const line = parseInt(target.dataset.mediaLine!, 10)
      emit('media-click', line)
    }
    mediaClickTarget = null
  }

  function handleDragStart(e: DragEvent) {
    if (getMode() !== 'block') return
    const target = e.target as HTMLElement

    // Block drag (data-src-block)
    const blockEl = target.closest('[data-src-block]') as HTMLElement | null
    if (blockEl) {
      dragFromBlockIndex = parseInt(blockEl.dataset.srcBlock!, 10)
      dragFromMediaLine = null
      blockEl.classList.add('block-dragging')
      e.dataTransfer!.effectAllowed = 'move'
      e.dataTransfer!.setData('text/plain', `block:${dragFromBlockIndex}`)
      return
    }

    // Legacy media drag
    const mediaEl = target.closest('[data-media-line]') as HTMLElement | null
    if (mediaEl) {
      dragFromMediaLine = parseInt(mediaEl.dataset.mediaLine!, 10)
      dragFromBlockIndex = null
      mediaEl.classList.add('media-dragging')
      e.dataTransfer!.effectAllowed = 'move'
      e.dataTransfer!.setData('text/plain', `media:${dragFromMediaLine}`)
    }
  }

  function handleDragOver(e: DragEvent) {
    const shadowRoot = getShadowRoot()
    if (getMode() !== 'block' || !shadowRoot) return
    if (dragFromBlockIndex === null && dragFromMediaLine === null) return
    e.preventDefault()
    e.stopPropagation()

    // Find the closest block element with data-src-block
    const target = e.target as HTMLElement
    const block = target.closest('[data-src-block]') as HTMLElement | null
    if (!block) return

    // Remove existing indicators
    shadowRoot.querySelectorAll('.drop-indicator').forEach(el => el.remove())

    // Determine before/after based on cursor position
    const rect = block.getBoundingClientRect()
    const midY = rect.top + rect.height / 2
    const position = e.clientY < midY ? 'before' : 'after'

    lastDragOverBlock = block
    lastDragOverPosition = position

    const indicator = document.createElement('div')
    indicator.className = 'drop-indicator'
    if (position === 'before') {
      block.parentNode?.insertBefore(indicator, block)
    } else {
      block.parentNode?.insertBefore(indicator, block.nextSibling)
    }
  }

  function handleDragEnd() {
    const shadowRoot = getShadowRoot()
    if (!shadowRoot) return
    dragFromBlockIndex = null
    dragFromMediaLine = null
    shadowRoot.querySelectorAll('.block-dragging, .media-dragging').forEach(el =>
      el.classList.remove('block-dragging', 'media-dragging'))
    shadowRoot.querySelectorAll('.drop-indicator').forEach(el => el.remove())
    lastDragOverBlock = null
  }

  function handleDrop(e: DragEvent) {
    const shadowRoot = getShadowRoot()
    if (!shadowRoot) return
    e.preventDefault()
    e.stopPropagation()

    // Capture values before cleanup resets them
    const fromBlock = dragFromBlockIndex
    const target = lastDragOverBlock
    const position = lastDragOverPosition

    // Clean up immediately to prevent double-fire
    handleDragEnd()

    if (fromBlock === null || !target) return

    const toBlockIndex = target.dataset.srcBlock != null
      ? parseInt(target.dataset.srcBlock, 10)
      : null

    if (toBlockIndex !== null && fromBlock !== toBlockIndex) {
      emit('block-drag', fromBlock, toBlockIndex, position)
    }
  }

  function setupEditMode() {
    const shadowRoot = getShadowRoot()
    if (!shadowRoot) return
    // Media elements: clickable for editing
    shadowRoot.querySelectorAll('[data-media-line]').forEach((el) => {
      el.classList.add('media-editable')
    })
    // Block elements: draggable for reordering
    shadowRoot.querySelectorAll('[data-src-block]').forEach((el) => {
      el.classList.add('block-draggable')
      ;(el as HTMLElement).draggable = true
    })
  }

  function clearEditMode() {
    const shadowRoot = getShadowRoot()
    if (!shadowRoot) return
    shadowRoot.querySelectorAll('[data-media-line]').forEach((el) => {
      el.classList.remove('media-editable', 'media-draggable')
      ;(el as HTMLElement).draggable = false
    })
    shadowRoot.querySelectorAll('[data-src-block]').forEach((el) => {
      el.classList.remove('block-draggable', 'block-dragging')
      ;(el as HTMLElement).draggable = false
    })
    shadowRoot.querySelectorAll('.drop-indicator').forEach(el => el.remove())
  }

  return {
    handleClick,
    handleMouseDown,
    handleMouseUp,
    handleDragStart,
    handleDragOver,
    handleDragEnd,
    handleDrop,
    setupEditMode,
    clearEditMode,
  }
}
