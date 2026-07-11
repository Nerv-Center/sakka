import type { Ref } from 'vue'

/**
 * Enhance interactive components inside the preview shadow DOM.
 *
 * Handles spoiler labels/ARIA, sortable tables, carousels (infinite loop,
 * autoplay, dots, touch/keyboard), and compare sliders (drag handle,
 * clip-path, video sync).
 *
 * This is a plain function (not a Vue composable with lifecycle hooks)
 * since it's called imperatively from PreviewPane.vue on each render.
 */
export function enhanceComponents(
  root: Element,
  containerRef: Ref<HTMLDivElement | null>,
) {
  // Spoiler: resolve i18n labels
  const lang = (navigator.language || 'en').split('-')[0]!.toLowerCase()
  root.querySelectorAll('.sakka-spoiler:not([data-label-set])').forEach((spoiler) => {
    (spoiler as HTMLElement).dataset.labelSet = '1'
    const raw = spoiler.getAttribute('data-labels')
    if (!raw) return
    try {
      const labels = JSON.parse(raw)
      const firstKey = Object.keys(labels)[0] ?? ''
      const text = labels[lang] || labels['en'] || (firstKey ? labels[firstKey] : '') || ''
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
        ths.forEach((h, i) => { h.dataset.sort = ''; h.textContent = baseText[i] ?? '' })
        th.dataset.sort = asc ? 'asc' : 'desc'
        th.textContent = (baseText[colIdx] ?? '') + (asc ? ' ▲' : ' ▼')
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
      const firstClone = slides[0]!.cloneNode(true) as HTMLElement
      const lastClone = slides[total - 1]!.cloneNode(true) as HTMLElement
      firstClone.classList.add('carousel-clone')
      lastClone.classList.add('carousel-clone')
      track.appendChild(firstClone)
      track.insertBefore(lastClone, slides[0]!)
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
    el.addEventListener('touchstart', (e) => { startX = e.touches[0]!.clientX }, { passive: true })
    el.addEventListener('touchend', (e) => {
      const dx = e.changedTouches[0]!.clientX - startX
      if (Math.abs(dx) > 40) { if (dx < 0) next(); else prev() }
    }, { passive: true })

    function resetAutoplay() {
      if (timer) clearInterval(timer)
      if (autoplay) timer = setInterval(next, interval)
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
      const x = 'touches' in e ? e.touches[0]!.clientX : e.clientX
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
    // Use shadow root's host for document-level listeners (rAF-throttled)
    const docTarget = containerRef.value ?? document
    let sliderRaf = false
    docTarget.addEventListener('mousemove', ((e: Event) => {
      if (!dragging || sliderRaf) return
      sliderRaf = true
      const evt = e as MouseEvent
      requestAnimationFrame(() => { sliderRaf = false; if (dragging) updatePosition(pctFromEvent(evt)) })
    }) as EventListener)
    docTarget.addEventListener('mouseup', () => { dragging = false })

    el.addEventListener('touchstart', (e) => {
      if (playBtn?.contains(e.target as Node)) return
      dragging = true
      updatePosition(pctFromEvent(e))
    }, { passive: true })
    docTarget.addEventListener('touchmove', ((e: Event) => {
      if (!dragging || sliderRaf) return
      sliderRaf = true
      const evt = e as TouchEvent
      requestAnimationFrame(() => { sliderRaf = false; if (dragging) updatePosition(pctFromEvent(evt)) })
    }) as EventListener, { passive: true })
    docTarget.addEventListener('touchend', () => { dragging = false })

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

      setInterval(() => {
        if (playing && afterVideo && Math.abs(beforeMedia!.currentTime - afterVideo.currentTime) > 0.1) {
          afterVideo.currentTime = beforeMedia!.currentTime
        }
      }, 500)
    } else if (playBtn) {
      playBtn.style.display = 'none'
    }
  })
}
