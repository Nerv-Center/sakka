import { ref, watch, onBeforeUnmount, type ShallowRef } from 'vue'
import type { EditorView } from '@codemirror/view'
import { STORAGE_KEYS } from '@/utils/storage-keys'

const STORAGE_KEY = STORAGE_KEYS.EDITOR_SPLIT
const LOCK_KEY = STORAGE_KEYS.EDITOR_SPLIT_LOCKED
const MIN_RATIO = 15 // minimum % for either side
const MAX_RATIO = 85

/**
 * Draggable split ratio between two flex panes.
 * Ratio represents the left (editor) pane's width as a percentage
 * of the editor+preview area only (excludes sidebar).
 *
 * Pass `editorView` so CM6 gets remeasured on resize.
 */
export function useResizableSplit(editorView: ShallowRef<EditorView | null>) {
  const ratio = ref(parseFloat(localStorage.getItem(STORAGE_KEY) ?? '50'))
  const locked = ref(localStorage.getItem(LOCK_KEY) === '1')
  const dragging = ref(false)

  let splitZoneLeft = 0
  let splitZoneWidth = 0

  function toggleLock() {
    locked.value = !locked.value
    localStorage.setItem(LOCK_KEY, locked.value ? '1' : '0')
  }

  function startDrag(e: MouseEvent, splitZone: HTMLElement) {
    if (locked.value) return
    e.preventDefault()
    const rect = splitZone.getBoundingClientRect()
    splitZoneLeft = rect.left
    splitZoneWidth = rect.width
    dragging.value = true
    document.addEventListener('mousemove', onDrag)
    document.addEventListener('mouseup', stopDrag)
    document.body.style.cursor = 'col-resize'
    document.body.style.userSelect = 'none'
  }

  function onDrag(e: MouseEvent) {
    if (!splitZoneWidth) return
    const x = e.clientX - splitZoneLeft
    const pct = Math.round((x / splitZoneWidth) * 100)
    ratio.value = Math.max(MIN_RATIO, Math.min(MAX_RATIO, pct))
  }

  function stopDrag() {
    dragging.value = false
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

  watch(ratio, () => {
    editorView.value?.requestMeasure()
  })

  onBeforeUnmount(() => {
    document.removeEventListener('mousemove', onDrag)
    document.removeEventListener('mouseup', stopDrag)
  })

  return { ratio, locked, dragging, startDrag, resetRatio, toggleLock }
}
