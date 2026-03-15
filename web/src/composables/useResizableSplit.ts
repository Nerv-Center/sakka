import { ref, onBeforeUnmount } from 'vue'

const STORAGE_KEY = 'sakka-editor-split'
const MIN_RATIO = 15 // minimum % for either side
const MAX_RATIO = 85

/**
 * Draggable split ratio between two flex panes.
 * Ratio represents the left pane's width as a percentage.
 */
export function useResizableSplit() {
  const ratio = ref(parseFloat(localStorage.getItem(STORAGE_KEY) ?? '50'))
  const dragging = ref(false)

  let containerEl: HTMLElement | null = null

  function startDrag(e: MouseEvent, container: HTMLElement) {
    e.preventDefault()
    containerEl = container
    dragging.value = true
    document.addEventListener('mousemove', onDrag)
    document.addEventListener('mouseup', stopDrag)
    document.body.style.cursor = 'col-resize'
    document.body.style.userSelect = 'none'
  }

  function onDrag(e: MouseEvent) {
    if (!containerEl) return
    const rect = containerEl.getBoundingClientRect()
    const x = e.clientX - rect.left
    const pct = Math.round((x / rect.width) * 100)
    ratio.value = Math.max(MIN_RATIO, Math.min(MAX_RATIO, pct))
  }

  function stopDrag() {
    dragging.value = false
    containerEl = null
    document.removeEventListener('mousemove', onDrag)
    document.removeEventListener('mouseup', stopDrag)
    document.body.style.cursor = ''
    document.body.style.userSelect = ''
    localStorage.setItem(STORAGE_KEY, String(ratio.value))
  }

  function resetRatio() {
    ratio.value = 50
    localStorage.setItem(STORAGE_KEY, '50')
  }

  onBeforeUnmount(() => {
    document.removeEventListener('mousemove', onDrag)
    document.removeEventListener('mouseup', stopDrag)
  })

  return { ratio, dragging, startDrag, resetRatio }
}
