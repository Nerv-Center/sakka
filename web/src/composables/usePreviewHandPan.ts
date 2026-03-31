import type { Ref } from 'vue'
import type { PreviewMode } from '@/components/editor/PreviewPane.vue'

/**
 * Hand-pan (grab-to-scroll) logic for the preview pane.
 *
 * Returns mousedown/mousemove/mouseup handlers that implement
 * grab-to-scroll when mode === 'pan'.
 */
export function usePreviewHandPan(
  getMode: () => PreviewMode,
  containerRef: Ref<HTMLDivElement | null>,
) {
  let handActive = false
  let handStartX = 0
  let handStartY = 0
  let handScrollX = 0
  let handScrollY = 0

  function handleHandDown(e: MouseEvent) {
    if (getMode() !== 'pan') return
    const host = containerRef.value
    if (!host) return
    handActive = true
    handStartX = e.clientX
    handStartY = e.clientY
    handScrollX = host.scrollLeft
    handScrollY = host.scrollTop
    host.shadowRoot?.host.classList.add('grabbing')
  }

  function handleHandMove(e: MouseEvent) {
    if (!handActive) return
    const host = containerRef.value
    if (!host) return
    // Scroll the shadow root host (which has overflow: auto via :host)
    // The shadow root's scrollable container is the host element itself
    const dx = e.clientX - handStartX
    const dy = e.clientY - handStartY
    host.scrollLeft = handScrollX - dx
    host.scrollTop = handScrollY - dy
  }

  function handleHandUp() {
    if (!handActive) return
    handActive = false
    containerRef.value?.shadowRoot?.host.classList.remove('grabbing')
  }

  return {
    handleHandDown,
    handleHandMove,
    handleHandUp,
  }
}
