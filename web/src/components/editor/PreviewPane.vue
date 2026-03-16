<script setup lang="ts">
import { ref, watch, onMounted, onBeforeUnmount } from 'vue'

const props = defineProps<{
  html: string
  editMode: boolean
}>()

const emit = defineEmits<{
  'media-click': [line: number]
  'media-drag': [fromLine: number, toLine: number, position: 'before' | 'after']
}>()

const containerRef = ref<HTMLDivElement | null>(null)
let shadowRoot: ShadowRoot | null = null

const baseStyles = `
  <style>
    :host { display: block; height: 100%; overflow: auto; background: #fff; }
    body, .preview-root {
      font-family: system-ui, -apple-system, sans-serif;
      padding: 1.5rem;
      max-width: none;
      margin: 0;
      line-height: 1.6;
      color: #374151;
    }
    img { max-width: 100%; }
    /* Edit mode styles */
    [data-media-line].media-editable {
      cursor: pointer;
      outline: 2px solid transparent;
      transition: outline-color 0.15s;
      border-radius: 8px;
    }
    [data-media-line].media-editable:hover {
      outline-color: #818cf8;
    }
    /* Drag styles */
    [data-media-line].media-draggable {
      cursor: grab;
    }
    [data-media-line].media-dragging {
      opacity: 0.4;
    }
    .drop-indicator {
      height: 3px;
      background: #4f46e5;
      border-radius: 2px;
      margin: 4px 0;
      pointer-events: none;
    }
  </style>
`

function render() {
  if (!shadowRoot) return
  const wrapper = shadowRoot.querySelector('.preview-root')
  if (wrapper) {
    wrapper.innerHTML = props.html
  }
  if (props.editMode) {
    setupEditMode()
  }
}

function setupEditMode() {
  if (!shadowRoot) return
  const mediaEls = shadowRoot.querySelectorAll('[data-media-line]')
  mediaEls.forEach((el) => {
    el.classList.add('media-editable')
    // Drag-to-reorder disabled until engine provides block boundaries
    // ;(el as HTMLElement).draggable = true
  })
}

function clearEditMode() {
  if (!shadowRoot) return
  const mediaEls = shadowRoot.querySelectorAll('[data-media-line]')
  mediaEls.forEach((el) => {
    el.classList.remove('media-editable', 'media-draggable')
    ;(el as HTMLElement).draggable = false
  })
  // Remove any leftover drop indicators
  shadowRoot.querySelectorAll('.drop-indicator').forEach(el => el.remove())
}

// --- Event handlers (attached to shadow root) ---
let dragFromLine: number | null = null
let lastDragOverBlock: HTMLElement | null = null
let lastDragOverPosition: 'before' | 'after' = 'after'

function handleClick(e: Event) {
  if (!props.editMode) return
  const target = (e.target as HTMLElement).closest('[data-media-line]') as HTMLElement | null
  if (!target) return
  e.preventDefault()
  const line = parseInt(target.dataset.mediaLine!, 10)
  emit('media-click', line)
}

function handleDragStart(e: DragEvent) {
  if (!props.editMode) return
  const target = (e.target as HTMLElement).closest('[data-media-line]') as HTMLElement | null
  if (!target) return
  dragFromLine = parseInt(target.dataset.mediaLine!, 10)
  target.classList.add('media-dragging')
  e.dataTransfer!.effectAllowed = 'move'
  e.dataTransfer!.setData('text/plain', String(dragFromLine))
}

function handleDragOver(e: DragEvent) {
  if (!props.editMode || !shadowRoot) return
  // MUST preventDefault on every dragover for drop to work
  e.preventDefault()
  e.stopPropagation()
  if (dragFromLine === null) return

  // Find the closest block-level element to show drop indicator
  const target = e.target as HTMLElement
  const block = target.closest('p, h1, h2, h3, h4, h5, h6, figure, div[style], [data-media-line]') as HTMLElement | null
  if (!block) return

  // Remove existing indicators
  shadowRoot.querySelectorAll('.drop-indicator').forEach(el => el.remove())

  // Determine if we're in the top or bottom half
  const rect = block.getBoundingClientRect()
  const midY = rect.top + rect.height / 2
  const position = e.clientY < midY ? 'before' : 'after'

  // Track for the drop handler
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

function handleDragEnd(e: DragEvent) {
  if (!shadowRoot) return
  dragFromLine = null
  shadowRoot.querySelectorAll('.media-dragging').forEach(el => el.classList.remove('media-dragging'))
  shadowRoot.querySelectorAll('.drop-indicator').forEach(el => el.remove())
}

function handleDrop(e: DragEvent) {
  if (dragFromLine === null || !shadowRoot) return
  e.preventDefault()

  // Clean up indicators
  shadowRoot.querySelectorAll('.drop-indicator').forEach(el => el.remove())
  shadowRoot.querySelectorAll('.media-dragging').forEach(el => el.classList.remove('media-dragging'))

  // Get all media elements
  const allMedia = Array.from(shadowRoot.querySelectorAll('[data-media-line]')) as HTMLElement[]

  const block = lastDragOverBlock
  if (!block) { dragFromLine = null; return }

  // Check if the drop target is directly a media element
  const directMedia = block.closest('[data-media-line]') as HTMLElement | null
  let toLine: number
  let bestPosition = lastDragOverPosition

  if (directMedia && parseInt(directMedia.dataset.mediaLine!, 10) !== dragFromLine) {
    toLine = parseInt(directMedia.dataset.mediaLine!, 10)
  } else {
    // Dropped on a non-media element — find nearest other media by Y position
    const blockRect = block.getBoundingClientRect()
    const dropY = blockRect.top + (lastDragOverPosition === 'before' ? 0 : blockRect.height)

    let bestTarget: HTMLElement | null = null
    let bestDist = Infinity

    for (const m of allMedia) {
      const line = parseInt(m.dataset.mediaLine!, 10)
      if (line === dragFromLine) continue
      const mRect = m.getBoundingClientRect()

      const distBefore = Math.abs(dropY - mRect.top)
      if (distBefore < bestDist) {
        bestDist = distBefore
        bestTarget = m
        bestPosition = 'before'
      }
      const distAfter = Math.abs(dropY - mRect.bottom)
      if (distAfter < bestDist) {
        bestDist = distAfter
        bestTarget = m
        bestPosition = 'after'
      }
    }

    if (!bestTarget) {
      // Only one image and dropped elsewhere — use line count to determine position
      // Move to the end of the document if dropped below, or beginning if above
      const wrapper = shadowRoot.querySelector('.preview-root') as HTMLElement
      if (wrapper) {
        const wrapperRect = wrapper.getBoundingClientRect()
        const midY = wrapperRect.top + wrapperRect.height / 2
        const dropMidY = blockRect.top + blockRect.height / 2
        // Emit with a synthetic target: line 1 (before) or last line (after)
        const doc = dragFromLine // we only know the from line
        toLine = dropMidY < midY ? 1 : -1 // -1 = end of document
        bestPosition = dropMidY < midY ? 'before' : 'after'
      } else {
        dragFromLine = null; lastDragOverBlock = null; return
      }
    } else {
      toLine = parseInt(bestTarget.dataset.mediaLine!, 10)
    }
  }

  if (dragFromLine !== toLine) {
    emit('media-drag', dragFromLine, toLine, bestPosition)
  }

  dragFromLine = null
  lastDragOverBlock = null
}

let previewRoot: HTMLElement | null = null

onMounted(() => {
  if (!containerRef.value) return
  shadowRoot = containerRef.value.attachShadow({ mode: 'open' })
  shadowRoot.innerHTML = baseStyles + '<div class="preview-root"></div>'
  previewRoot = shadowRoot.querySelector('.preview-root') as HTMLElement

  // Attach click to shadow root (works for non-draggable clicks)
  shadowRoot.addEventListener('click', handleClick)

  // Attach drag events to the preview-root div for reliable delegation
  previewRoot.addEventListener('dragstart', handleDragStart as EventListener)
  previewRoot.addEventListener('dragover', handleDragOver as EventListener)
  previewRoot.addEventListener('dragend', handleDragEnd as EventListener)
  previewRoot.addEventListener('drop', handleDrop as EventListener)

  render()
})

watch(() => props.html, render)
watch(() => props.editMode, (on) => {
  if (on) setupEditMode()
  else clearEditMode()
})

onBeforeUnmount(() => {
  if (shadowRoot) shadowRoot.removeEventListener('click', handleClick)
  if (previewRoot) {
    previewRoot.removeEventListener('dragstart', handleDragStart as EventListener)
    previewRoot.removeEventListener('dragover', handleDragOver as EventListener)
    previewRoot.removeEventListener('dragend', handleDragEnd as EventListener)
    previewRoot.removeEventListener('drop', handleDrop as EventListener)
  }
})
</script>

<template>
  <div ref="containerRef" class="w-full flex-1"></div>
</template>
