<script setup lang="ts">
import { ref, watch, onMounted, onBeforeUnmount } from 'vue'
import { injectBlockAttrs, type SourceBlock } from '@/editor/blockMap'
import { enhanceComponents } from '@/composables/usePreviewEnhancements'
import { usePreviewDragReorder } from '@/composables/usePreviewDragReorder'
import { usePreviewHandPan } from '@/composables/usePreviewHandPan'
import { resolveWikilinksInDom, type SlugInfo } from '@/editor/resolveWikilinksFrontend'
import { useRouter } from 'vue-router'
import previewCss from './preview.css?raw'

export type PreviewMode = 'browse' | 'pan' | 'block'

const props = defineProps<{
  html: string
  mode: PreviewMode
  /** Source blocks for drag-to-reorder annotation */
  blocks?: SourceBlock[]
  /** Slug → info map for resolving [[wikilink]] placeholders in the preview */
  slugInfo?: Map<string, SlugInfo>
  /** Space slug used to build /write/<space>/... editor URLs for wikilinks */
  spaceSlug?: string
}>()

const emit = defineEmits<{
  'media-click': [line: number]
  'media-drag': [fromLine: number, toLine: number, position: 'before' | 'after']
  'block-drag': [fromIndex: number, toIndex: number, position: 'before' | 'after']
}>()

const containerRef = ref<HTMLDivElement | null>(null)
let shadowRoot: ShadowRoot | null = null

const {
  handleClick,
  handleMouseDown,
  handleMouseUp,
  handleDragStart,
  handleDragOver,
  handleDragEnd,
  handleDrop,
  setupEditMode,
  clearEditMode,
} = usePreviewDragReorder(
  () => props.mode,
  () => shadowRoot,
  emit,
)

const {
  handleHandDown,
  handleHandMove,
  handleHandUp,
} = usePreviewHandPan(
  () => props.mode,
  containerRef,
)

const router = useRouter()

// Resolved wikilinks point at the in-app editor route (/write/<space>/...).
// Intercept their clicks so navigation goes through the router — that applies
// the SPA base (/_kanri/) and keeps it a client-side route change instead of a
// full reload to a base-less path.
function handleWikilinkClick(e: Event) {
  const target = e.target as HTMLElement | null
  const a = target?.closest('a.wikilink-resolved') as HTMLAnchorElement | null
  if (!a) return
  const href = a.getAttribute('href')
  if (!href || href === '#') return
  e.preventDefault()
  router.push(href)
}

const baseStyles = `
  <svg xmlns="http://www.w3.org/2000/svg"
       style="position:absolute;width:0;height:0;overflow:hidden" aria-hidden="true">
    <filter id="sp-pixelate" x="0%" y="0%" width="100%" height="100%"
            color-interpolation-filters="sRGB">
      <feFlood x="4" y="4" height="2" width="2"/>
      <feComposite width="10" height="10"/>
      <feTile result="a"/>
      <feComposite in="SourceGraphic" in2="a" operator="in"/>
      <feMorphology operator="dilate" radius="5"/>
    </filter>
    <filter id="sp-pixelate-censored" x="0%" y="0%" width="100%" height="100%"
            color-interpolation-filters="sRGB">
      <feGaussianBlur in="SourceGraphic" stdDeviation="1.5" result="blurred"/>
      <feFlood x="4" y="4" height="2" width="2"/>
      <feComposite width="10" height="10"/>
      <feTile result="a"/>
      <feComposite in="blurred" in2="a" operator="in"/>
      <feMorphology operator="dilate" radius="5"/>
    </filter>
  </svg>
  <style>${previewCss}</style>
`

function render() {
  if (!shadowRoot) return
  const wrapper = shadowRoot.querySelector('.preview-root') as HTMLElement | null
  if (wrapper) {
    wrapper.innerHTML = props.html
    // Inject source block attributes for drag-to-reorder
    if (props.blocks?.length) {
      injectBlockAttrs(wrapper, props.blocks)
    }
    // Run component enhancements (spoiler labels, sortable tables, etc.)
    enhanceComponents(wrapper, containerRef)
    // Resolve [[wikilink]] placeholder anchors emitted by the Typst compiler
    if (props.slugInfo && props.spaceSlug) {
      resolveWikilinksInDom(wrapper, props.slugInfo, props.spaceSlug)
    }
  }
  if (props.mode === 'block') {
    setupEditMode()
  }
}

let previewRoot: HTMLElement | null = null

onMounted(() => {
  if (!containerRef.value) return
  shadowRoot = containerRef.value.attachShadow({ mode: 'open' })
  shadowRoot.innerHTML = baseStyles + '<div class="preview-root"></div>'
  previewRoot = shadowRoot.querySelector('.preview-root') as HTMLElement

  // Attach click to shadow root (works for non-draggable clicks)
  shadowRoot.addEventListener('click', handleClick)
  shadowRoot.addEventListener('click', handleWikilinkClick)

  // Hand mode: grab-to-scroll (active when NOT in edit mode)
  containerRef.value.addEventListener('mousedown', handleHandDown)
  document.addEventListener('mousemove', handleHandMove)
  document.addEventListener('mouseup', handleHandUp)
  applyModeClass(props.mode)

  // Attach drag events to the preview-root div for reliable delegation
  previewRoot.addEventListener('dragstart', handleDragStart as EventListener)
  previewRoot.addEventListener('dragover', handleDragOver as EventListener)
  previewRoot.addEventListener('dragend', handleDragEnd as EventListener)
  previewRoot.addEventListener('drop', handleDrop as EventListener)
  previewRoot.addEventListener('mousedown', handleMouseDown as EventListener)
  previewRoot.addEventListener('mouseup', handleMouseUp as EventListener)

  render()
})

watch(() => props.html, render)
function applyModeClass(mode: PreviewMode) {
  if (!shadowRoot) return
  const host = shadowRoot.host
  host.classList.remove('pan-mode', 'browse-mode')
  clearEditMode()
  if (mode === 'pan') {
    host.classList.add('pan-mode')
  } else if (mode === 'block') {
    setupEditMode()
  }
  // browse mode: no special class, normal interaction
}

watch(() => props.mode, applyModeClass)

onBeforeUnmount(() => {
  if (shadowRoot) {
    shadowRoot.removeEventListener('click', handleClick)
    shadowRoot.removeEventListener('click', handleWikilinkClick)
  }
  containerRef.value?.removeEventListener('mousedown', handleHandDown)
  document.removeEventListener('mousemove', handleHandMove)
  document.removeEventListener('mouseup', handleHandUp)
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
