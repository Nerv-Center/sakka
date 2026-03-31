<script setup lang="ts">
import { ref, watch, onMounted, onBeforeUnmount } from 'vue'
import { injectBlockAttrs, type SourceBlock } from '@/editor/blockMap'

export type PreviewMode = 'browse' | 'pan' | 'block'

const props = defineProps<{
  html: string
  mode: PreviewMode
  /** Source blocks for drag-to-reorder annotation */
  blocks?: SourceBlock[]
  /** Theme CSS to inject into the Shadow DOM for accurate preview */
  themeCss?: string
}>()

const emit = defineEmits<{
  'media-click': [line: number]
  'media-drag': [fromLine: number, toLine: number, position: 'before' | 'after']
  'block-drag': [fromIndex: number, toIndex: number, position: 'before' | 'after']
}>()

const containerRef = ref<HTMLDivElement | null>(null)
let shadowRoot: ShadowRoot | null = null

// --- Enhancement cleanup tracking ---
// Compare slider and carousel attach document-level listeners and intervals
// that must be cleaned up before each re-render and on unmount.
type Cleanup = () => void
let enhancementCleanups: Cleanup[] = []

function trackListener(target: EventTarget, event: string, handler: EventListenerOrEventListenerObject, options?: AddEventListenerOptions) {
  target.addEventListener(event, handler, options)
  enhancementCleanups.push(() => target.removeEventListener(event, handler, options))
}

function trackInterval(id: ReturnType<typeof setInterval>) {
  enhancementCleanups.push(() => clearInterval(id))
}

function clearEnhancements() {
  for (const cleanup of enhancementCleanups) cleanup()
  enhancementCleanups = []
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
    [data-media-line].media-dragging,
    [data-src-block].block-dragging {
      opacity: 0.3;
    }
    .drop-indicator {
      height: 3px;
      background: #4f46e5;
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
  </style>
`

function render() {
  if (!shadowRoot) return
  clearEnhancements()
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
    enhanceComponents(wrapper)
  }
  if (props.mode === 'block') {
    setupEditMode()
  }
}

/** Enhance interactive components inside the preview (scoped to the wrapper, not document) */
function enhanceComponents(root: Element) {
  // Spoiler: resolve i18n labels
  const lang = (navigator.language || 'en').split('-')[0].toLowerCase()
  root.querySelectorAll('.sakka-spoiler:not([data-label-set])').forEach((spoiler) => {
    (spoiler as HTMLElement).dataset.labelSet = '1'
    const raw = spoiler.getAttribute('data-labels')
    if (!raw) return
    try {
      const labels = JSON.parse(raw)
      const text = labels[lang] || labels['en'] || labels[Object.keys(labels)[0]] || ''
      if (text) {
        spoiler.querySelectorAll('.sp-btn-label').forEach((el) => { el.textContent = text })
      }
    } catch { /* ignore */ }
  })

  // Spoiler: wire checkbox + ARIA + click-to-rehide
  root.querySelectorAll('.sp-toggle:not([data-enhanced])').forEach((checkbox) => {
    const cb = checkbox as HTMLInputElement
    cb.dataset.enhanced = '1'
    const spoiler = cb.closest('.sakka-spoiler')
    const wrap = spoiler ? spoiler.querySelector('.sp-wrap') : cb.nextElementSibling
    const btn = wrap ? wrap.querySelector('.sp-btn') as HTMLElement | null : null
    const body = wrap ? wrap.querySelector('.sp-body') as HTMLElement | null : null

    if (btn) {
      btn.setAttribute('role', 'button')
      btn.setAttribute('tabindex', '0')
      btn.setAttribute('aria-expanded', 'false')
      btn.addEventListener('keydown', (e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault()
          cb.checked = true
          cb.dispatchEvent(new Event('change'))
        }
      })
      cb.addEventListener('change', () => {
        btn.setAttribute('aria-expanded', cb.checked ? 'true' : 'false')
      })
    }

    if (body && !body.querySelector('video')) {
      body.addEventListener('click', () => {
        if (!cb.checked) return
        cb.checked = false
        cb.dispatchEvent(new Event('change'))
      })
    }
  })

  // Redacted (inline spoiler): click to toggle
  root.querySelectorAll('.sp-redacted:not([data-enhanced])').forEach((el) => {
    const htmlEl = el as HTMLElement
    htmlEl.dataset.enhanced = '1'
    htmlEl.setAttribute('role', 'button')
    htmlEl.setAttribute('tabindex', '0')
    htmlEl.addEventListener('click', () => { htmlEl.classList.toggle('revealed') })
    htmlEl.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); htmlEl.click() }
    })
  })

  // Sortable tables
  root.querySelectorAll('table.sortable:not([data-enhanced])').forEach((table) => {
    (table as HTMLElement).dataset.enhanced = '1'
    const headerRow = table.querySelector('thead tr')
    if (!headerRow) return
    const ths = Array.from(headerRow.children) as HTMLElement[]
    const baseText = ths.map(th => th.textContent || '')

    ths.forEach((th, colIdx) => {
      th.style.cursor = 'pointer'
      th.style.userSelect = 'none'
      th.addEventListener('click', () => {
        const tbody = table.querySelector('tbody')
        if (!tbody) return
        const rows = Array.from(tbody.querySelectorAll('tr'))
        const asc = th.dataset.sort !== 'asc'
        ths.forEach((h, i) => { h.dataset.sort = ''; h.textContent = baseText[i] })
        th.dataset.sort = asc ? 'asc' : 'desc'
        th.textContent = baseText[colIdx] + (asc ? ' ▲' : ' ▼')
        rows.sort((a, b) => {
          const aText = (a.children[colIdx]?.textContent || '').trim()
          const bText = (b.children[colIdx]?.textContent || '').trim()
          const aNum = parseFloat(aText), bNum = parseFloat(bText)
          if (!isNaN(aNum) && !isNaN(bNum)) return asc ? aNum - bNum : bNum - aNum
          return asc ? aText.localeCompare(bText) : bText.localeCompare(aText)
        })
        rows.forEach(row => tbody.appendChild(row))
      })
    })
  })

  // Carousel — infinite loop via clone slides
  root.querySelectorAll('.sakka-carousel:not([data-enhanced])').forEach((carousel) => {
    const el = carousel as HTMLElement
    el.dataset.enhanced = '1'
    const track = el.querySelector('.carousel-track') as HTMLElement | null
    const slides = Array.from(el.querySelectorAll('.carousel-slide'))
    const prevBtn = el.querySelector('.carousel-prev')
    const nextBtn = el.querySelector('.carousel-next')
    const dotsEl = el.querySelector('.carousel-dots')
    if (!track || slides.length < 2) return

    const total = slides.length
    const loop = el.dataset.loop !== 'false'
    const autoplay = el.dataset.autoplay === 'true'
    const interval = parseInt(el.dataset.interval || '') || 5000
    let timer: ReturnType<typeof setInterval> | null = null
    let transitioning = false

    // Clone first and last slides for seamless infinite loop
    if (loop) {
      const firstClone = slides[0].cloneNode(true) as HTMLElement
      const lastClone = slides[total - 1].cloneNode(true) as HTMLElement
      firstClone.classList.add('carousel-clone')
      lastClone.classList.add('carousel-clone')
      track.appendChild(firstClone)
      track.insertBefore(lastClone, slides[0])
    }

    // Position: in loop mode, offset by 1 to account for prepended clone
    let pos = loop ? 1 : 0

    track.style.transition = 'transform 0.4s ease'
    track.style.transform = `translateX(-${pos * 100}%)`

    // Build dots
    const dots: HTMLElement[] = []
    if (dotsEl) {
      slides.forEach((_, i) => {
        const dot = document.createElement('button')
        dot.className = 'carousel-dot' + (i === 0 ? ' carousel-dot-active' : '')
        dot.setAttribute('aria-label', `Go to slide ${i + 1}`)
        dot.addEventListener('click', () => goTo(i))
        dotsEl.appendChild(dot)
        dots.push(dot)
      })
    }

    function updateDots() {
      const realIdx = loop ? pos - 1 : pos
      dots.forEach((d, i) => d.classList.toggle('carousel-dot-active', i === realIdx))
    }

    function goTo(realIdx: number) {
      if (transitioning) return
      if (loop) {
        pos = realIdx + 1 // offset for prepended clone
      } else {
        pos = Math.max(0, Math.min(total - 1, realIdx))
      }
      transitioning = true
      track!.style.transition = 'transform 0.4s ease'
      track!.style.transform = `translateX(-${pos * 100}%)`
      updateDots()
      resetAutoplay()
    }

    function next() {
      if (transitioning) return
      pos++
      transitioning = true
      track!.style.transition = 'transform 0.4s ease'
      track!.style.transform = `translateX(-${pos * 100}%)`
      updateDots()
      resetAutoplay()
    }

    function prev() {
      if (transitioning) return
      pos--
      transitioning = true
      track!.style.transition = 'transform 0.4s ease'
      track!.style.transform = `translateX(-${pos * 100}%)`
      updateDots()
      resetAutoplay()
    }

    // After transition ends, silently jump if we're on a clone
    track.addEventListener('transitionend', () => {
      transitioning = false
      if (!loop) return
      // Landed on the appended first-clone (past the last real slide)
      if (pos >= total + 1) {
        pos = 1
        track!.style.transition = 'none'
        track!.style.transform = `translateX(-${pos * 100}%)`
      }
      // Landed on the prepended last-clone (before the first real slide)
      if (pos <= 0) {
        pos = total
        track!.style.transition = 'none'
        track!.style.transform = `translateX(-${pos * 100}%)`
      }
      updateDots()
    })

    prevBtn?.addEventListener('click', prev)
    nextBtn?.addEventListener('click', next)

    el.setAttribute('tabindex', '0')
    el.addEventListener('keydown', (e) => {
      if (e.key === 'ArrowLeft') { e.preventDefault(); prev() }
      if (e.key === 'ArrowRight') { e.preventDefault(); next() }
    })

    let startX = 0
    el.addEventListener('touchstart', (e) => { startX = e.touches[0].clientX }, { passive: true })
    el.addEventListener('touchend', (e) => {
      const dx = e.changedTouches[0].clientX - startX
      if (Math.abs(dx) > 40) { dx < 0 ? next() : prev() }
    }, { passive: true })

    function resetAutoplay() {
      if (timer) clearInterval(timer)
      if (autoplay) {
        timer = setInterval(next, interval)
        trackInterval(timer)
      }
    }
    resetAutoplay()
  })

  // Compare slider
  root.querySelectorAll('.sakka-compare:not([data-enhanced])').forEach((compare) => {
    const el = compare as HTMLElement
    el.dataset.enhanced = '1'
    const afterEl = el.querySelector('.compare-after') as HTMLElement | null
    const handle = el.querySelector('.compare-handle') as HTMLElement | null
    if (!afterEl || !handle) return

    const beforeMedia = el.querySelector('.compare-before') as HTMLVideoElement | null
    const afterMedia = afterEl.querySelector('video, img') as HTMLElement | null
    const playBtn = el.querySelector('.compare-play') as HTMLElement | null
    const isVideo = beforeMedia?.tagName === 'VIDEO'
    let dragging = false

    function updatePosition(pct: number) {
      pct = Math.max(0, Math.min(100, pct))
      // Use clip-path for bulletproof curtain effect
      afterEl!.style.clipPath = `inset(0 ${100 - pct}% 0 0)`
      afterEl!.style.width = '100%'
      handle!.style.left = pct + '%'
      handle!.setAttribute('aria-valuenow', String(Math.round(pct)))
    }

    function pctFromEvent(e: MouseEvent | TouchEvent) {
      const x = 'touches' in e ? e.touches[0].clientX : e.clientX
      const rect = el.getBoundingClientRect()
      return ((x - rect.left) / rect.width) * 100
    }

    updatePosition(parseFloat(el.dataset.position || '') || 50)

    function syncWidth() {
      if (afterMedia) (afterMedia as HTMLElement).style.width = el.offsetWidth + 'px'
    }
    syncWidth()
    // Re-sync after layout settles (Shadow DOM may not have dimensions immediately)
    requestAnimationFrame(syncWidth)

    el.addEventListener('mousedown', (e) => {
      if (playBtn?.contains(e.target as Node)) return
      dragging = true
      updatePosition(pctFromEvent(e))
    })
    // Use shadow root's host for document-level listeners (tracked for cleanup)
    const docTarget = containerRef.value ?? document
    trackListener(docTarget, 'mousemove', ((e: Event) => {
      if (dragging) updatePosition(pctFromEvent(e as MouseEvent))
    }) as EventListener)
    trackListener(docTarget, 'mouseup', () => { dragging = false })

    el.addEventListener('touchstart', (e) => {
      if (playBtn?.contains(e.target as Node)) return
      dragging = true
      updatePosition(pctFromEvent(e))
    }, { passive: true })
    trackListener(docTarget, 'touchmove', ((e: Event) => {
      if (dragging) updatePosition(pctFromEvent(e as TouchEvent))
    }) as EventListener, { passive: true })
    trackListener(docTarget, 'touchend', () => { dragging = false })

    handle.addEventListener('keydown', (e) => {
      const cur = parseFloat(handle.getAttribute('aria-valuenow') || '50')
      if (e.key === 'ArrowLeft') { e.preventDefault(); updatePosition(cur - 5) }
      if (e.key === 'ArrowRight') { e.preventDefault(); updatePosition(cur + 5) }
    })

    if (isVideo && playBtn && beforeMedia) {
      const afterVideo = afterEl.querySelector('video')
      let playing = false

      function togglePlay() {
        if (playing) {
          beforeMedia!.pause()
          afterVideo?.pause()
          playBtn!.classList.remove('is-playing')
        } else {
          beforeMedia!.play()
          afterVideo?.play()
          playBtn!.classList.add('is-playing')
        }
        playing = !playing
      }

      playBtn.addEventListener('click', (e) => { e.stopPropagation(); togglePlay() })

      trackInterval(setInterval(() => {
        if (playing && afterVideo && Math.abs(beforeMedia!.currentTime - afterVideo.currentTime) > 0.1) {
          afterVideo.currentTime = beforeMedia!.currentTime
        }
      }, 500))
    } else if (playBtn) {
      playBtn.style.display = 'none'
    }
  })
}

function setupEditMode() {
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

// --- Event handlers (attached to shadow root) ---
let dragFromBlockIndex: number | null = null
let dragFromMediaLine: number | null = null
let lastDragOverBlock: HTMLElement | null = null
let lastDragOverPosition: 'before' | 'after' = 'after'

function handleClick(e: Event) {
  if (props.mode !== 'block') return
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
let mediaClickTarget: HTMLElement | null = null

function handleMouseDown(e: MouseEvent) {
  if (props.mode !== 'block') return
  const target = (e.target as HTMLElement).closest('[data-media-line]') as HTMLElement | null
  if (target) {
    mediaClickTarget = target
  }
}

function handleMouseUp(e: MouseEvent) {
  if (props.mode !== 'block' || !mediaClickTarget) return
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
  if (props.mode !== 'block') return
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
  if (props.mode !== 'block' || !shadowRoot) return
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
  if (!shadowRoot) return
  dragFromBlockIndex = null
  dragFromMediaLine = null
  shadowRoot.querySelectorAll('.block-dragging, .media-dragging').forEach(el =>
    el.classList.remove('block-dragging', 'media-dragging'))
  shadowRoot.querySelectorAll('.drop-indicator').forEach(el => el.remove())
  lastDragOverBlock = null
}

function handleDrop(e: DragEvent) {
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

// --- Hand mode (grab-to-scroll) ---
let handActive = false
let handStartX = 0
let handStartY = 0
let handScrollX = 0
let handScrollY = 0

function handleHandDown(e: MouseEvent) {
  if (props.mode !== 'pan') return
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

let previewRoot: HTMLElement | null = null

onMounted(() => {
  if (!containerRef.value) return
  shadowRoot = containerRef.value.attachShadow({ mode: 'open' })
  shadowRoot.innerHTML = baseStyles + '<div class="preview-root"></div>'
  previewRoot = shadowRoot.querySelector('.preview-root') as HTMLElement

  // Attach click to shadow root (works for non-draggable clicks)
  shadowRoot.addEventListener('click', handleClick)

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
  clearEnhancements()
  if (shadowRoot) shadowRoot.removeEventListener('click', handleClick)
  containerRef.value?.removeEventListener('mousedown', handleHandDown)
  document.removeEventListener('mousemove', handleHandMove)
  document.removeEventListener('mouseup', handleHandUp)
  if (previewRoot) {
    previewRoot.removeEventListener('dragstart', handleDragStart as EventListener)
    previewRoot.removeEventListener('dragover', handleDragOver as EventListener)
    previewRoot.removeEventListener('dragend', handleDragEnd as EventListener)
    previewRoot.removeEventListener('drop', handleDrop as EventListener)
    previewRoot.removeEventListener('mousedown', handleMouseDown as EventListener)
    previewRoot.removeEventListener('mouseup', handleMouseUp as EventListener)
  }
})
</script>

<template>
  <div ref="containerRef" data-testid="preview-pane" class="w-full flex-1"></div>
</template>
