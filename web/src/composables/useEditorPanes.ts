import { computed, onBeforeUnmount, onMounted, ref } from 'vue'

// Shared with workspace navigation so its sidebar yields before panes collapse.
export const EDITOR_SPLIT_MIN_WIDTH = 900

/** Measure the space left by the shell, not the browser's outer width.
 * Pane switches only change visibility; callers keep drafts/iframes mounted. */
export function useEditorPanes() {
  const editorRoot = ref<HTMLElement | null>(null)
  const compact = ref(false)
  const activePane = ref<'controls' | 'preview'>('controls')
  let observer: ResizeObserver | undefined
  function measure(width: number) {
    // Ignore hidden ancestors: switching a parent tab must not reset the view.
    if (width > 0) compact.value = width < EDITOR_SPLIT_MIN_WIDTH
  }
  onMounted(() => {
    if (!editorRoot.value) return
    measure(editorRoot.value.getBoundingClientRect().width)
    if (typeof ResizeObserver === 'undefined') return
    observer = new ResizeObserver(entries => {
      const entry = entries[0]
      if (entry) measure(entry.contentRect.width)
    })
    observer.observe(editorRoot.value)
  })
  onBeforeUnmount(() => observer?.disconnect())
  return {
    editorRoot, compact, activePane,
    showControls: computed(() => !compact.value || activePane.value === 'controls'),
    showPreview: computed(() => !compact.value || activePane.value === 'preview'),
  }
}
