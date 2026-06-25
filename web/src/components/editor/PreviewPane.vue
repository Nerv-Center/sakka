<script setup lang="ts">
import { ref, watch, onMounted, onBeforeUnmount } from 'vue'
import { injectBlockAttrs, type SourceBlock } from '@/editor/blockMap'
import { enhanceComponents } from '@/composables/usePreviewEnhancements'
import { usePreviewDragReorder } from '@/composables/usePreviewDragReorder'
import { usePreviewHandPan } from '@/composables/usePreviewHandPan'
import { resolveWikilinksInDom, type SlugInfo } from '@/editor/resolveWikilinksFrontend'
import { useRouter } from 'vue-router'

export type PreviewMode = 'browse' | 'pan' | 'block'

const props = defineProps<{
  html: string
  mode: PreviewMode
  /** Source blocks for drag-to-reorder annotation */
  blocks?: SourceBlock[]
  /** Theme CSS to inject into the Shadow DOM for accurate preview */
  themeCss?: string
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
  <style>
    :host { display: block; height: 100%; overflow: auto; background: var(--admin-bg); }
    body, .preview-root {
      font-family: system-ui, -apple-system, sans-serif;
      padding: 1.5rem;
      max-width: none;
      margin: 0;
      line-height: 1.6;
      color: var(--admin-fg);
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
    [data-media-line].media-dragging,
    [data-src-block].block-dragging {
      opacity: 0.3;
    }
    .drop-indicator {
      height: 3px;
      background: var(--admin-accent, #4f46e5);
      border-radius: 2px;
      margin: 4px 0;
      pointer-events: none;
    }
    /* Block drag-to-reorder */
    [data-src-block].block-draggable {
      position: relative;
      cursor: grab;
      outline: 2px solid transparent;
      transition: outline-color 0.15s;
      border-radius: 4px;
    }
    [data-src-block].block-draggable:hover {
      outline-color: rgba(129, 140, 248, 0.4);
    }
    [data-src-block].block-draggable::before {
      content: '⠿';
      position: absolute;
      left: -22px;
      top: 4px;
      font-size: 14px;
      color: #818cf8;
      opacity: 0;
      transition: opacity 0.15s;
      pointer-events: none;
    }
    [data-src-block].block-draggable:hover::before {
      opacity: 0.6;
    }
    /* Hand mode: grab-to-scroll, all content interactions disabled */
    :host(.pan-mode) {
      cursor: grab;
      user-select: none;
    }
    :host(.pan-mode) .preview-root {
      pointer-events: none;
    }
    :host(.pan-mode.grabbing) {
      cursor: grabbing;
    }
    /* Spoiler fallback styles (in case theme CSS is outdated) */
    .sp-redacted { display: inline; position: relative; cursor: pointer; }
    .sp-redacted > .sp-redacted-text {
      background: currentColor; border-radius: 2px; padding: 0 2px;
      transition: background 0.25s ease; user-select: none;
    }
    .sp-redacted.revealed > .sp-redacted-text {
      background: transparent; user-select: auto;
    }
    .sp-redacted:not(.revealed):hover > .sp-redacted-text { opacity: 0.7; }
    /* Wikilink styles — resolved (known slug) and broken (unknown slug) */
    .wikilink-resolved {
      color: var(--admin-accent, #1e3d6f);
      background: var(--admin-accent-soft, #e8edf8);
      padding: 0 3px;
      border-radius: 3px;
      text-decoration: none;
      border-bottom: 1px dotted var(--admin-accent, #1e3d6f);
      cursor: pointer;
    }
    .wikilink-resolved:hover {
      filter: brightness(0.97);
    }
    .wikilink-broken {
      color: #be4b4b;
      background: #fef2f2;
      padding: 0 3px;
      border-radius: 3px;
      text-decoration: none;
      border-bottom: 1px dashed #fca5a5;
      cursor: help;
    }
  </style>
`

function render() {
  if (!shadowRoot) return
  // Update theme CSS if changed
  let themeEl = shadowRoot.querySelector('#theme-css') as HTMLStyleElement | null
  if (props.themeCss) {
    if (!themeEl) {
      themeEl = document.createElement('style')
      themeEl.id = 'theme-css'
      shadowRoot.insertBefore(themeEl, shadowRoot.querySelector('.preview-root'))
    }
    themeEl.textContent = props.themeCss
      .replace(/:root/g, ':host')
      + '\n:host { --spoiler-blur: 12px; --spoiler-placeholder-bg: #111; --spoiler-placeholder-fg: #fff; }'
  }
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
watch(() => props.themeCss, render)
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
