import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { Window } from 'happy-dom'
import { describe, expect, it } from 'vitest'

const source = readFileSync(resolve('../engine/scaffold/themes/vanilla-base/static/components.js'), 'utf8')

function setup(loop: boolean, autoplay = false, reduced = false) {
  const window = new Window({ url: 'http://localhost/' })
  const media = { matches: reduced, addEventListener: (_: string, handler: () => void) => { motionChanged = handler } }
  let motionChanged = () => {}
  window.matchMedia = (() => media) as unknown as typeof window.matchMedia
  const timers = new Map<number, () => void>()
  let timerId = 0
  window.setInterval = ((fn: () => void) => { timers.set(++timerId, fn); return timerId }) as typeof window.setInterval
  window.clearInterval = ((id: number) => timers.delete(id)) as typeof window.clearInterval
  const { document } = window
  document.body.innerHTML = `<div class="sakka-carousel" data-loop="${loop}" data-autoplay="${autoplay}">
    <div class="carousel-track"><div class="carousel-slide"><input aria-label="Caption" value="First"></div><div class="carousel-slide">Second</div></div>
    <button class="carousel-prev">Previous</button><button class="carousel-next">Next</button><div class="carousel-dots"></div>
  </div>`
  runInNewContext(source, { window, document, navigator: window.navigator })
  const carousel = document.querySelector('.sakka-carousel')!
  const track = document.querySelector('.carousel-track')!
  return {
    window, document, carousel, track, timers,
    reduce: (matches: boolean) => { media.matches = matches; motionChanged() },
    next: () => document.querySelector('button.carousel-next')!.click(),
    previous: () => document.querySelector('button.carousel-prev')!.click(),
    finish: () => track.dispatchEvent(new window.Event('transitionend')),
  }
}

describe('public carousel boundaries', () => {
  it('stops at both ends without locking subsequent navigation', async () => {
    const c = setup(false)
    try {
      const nextButton = c.document.querySelector('button.carousel-next')!
      nextButton.focus()
      c.next()
      c.finish()
      expect(nextButton.hasAttribute('disabled')).toBe(false)
      expect(nextButton.getAttribute('aria-disabled')).toBe('true')
      expect(c.track.style.transform).toBe('translateX(-100%)')
      c.next()
      expect(c.track.style.transform).toBe('translateX(-100%)')
      expect(c.document.querySelector('.carousel-dot-active')?.getAttribute('aria-label')).toBe('Go to slide 2')
      c.previous()
      c.finish()
      expect(c.track.style.transform).toBe('translateX(-0%)')
      c.previous()
      c.next()
      expect(c.track.style.transform).toBe('translateX(-100%)')
    } finally { await c.window.happyDOM.close() }
  })

  it('does not lock when selecting the already-active dot', async () => {
    const c = setup(false)
    try {
      c.document.querySelector('button.carousel-dot')!.click()
      c.next()
      expect(c.track.style.transform).toBe('translateX(-100%)')
    } finally { await c.window.happyDOM.close() }
  })

  it('clamps keyboard navigation at the first slide', async () => {
    const c = setup(false)
    try {
      c.carousel.dispatchEvent(new c.window.KeyboardEvent('keydown', { key: 'ArrowLeft' }))
      c.carousel.dispatchEvent(new c.window.KeyboardEvent('keydown', { key: 'ArrowRight' }))
      expect(c.track.style.transform).toBe('translateX(-100%)')
    } finally { await c.window.happyDOM.close() }
  })

  it('still wraps through the clone slides when looping', async () => {
    const c = setup(true)
    try {
      c.previous()
      c.finish()
      expect(c.track.style.transform).toBe('translateX(-200%)')
      c.next()
      c.finish()
      expect(c.track.style.transform).toBe('translateX(-100%)')
      expect(c.document.querySelector('.carousel-dot-active')?.getAttribute('aria-label')).toBe('Go to slide 1')
    } finally { await c.window.happyDOM.close() }
  })
})


describe('public carousel accessible motion controls', () => {
  it('stops autoplay on focus and resumes only through Play', async () => {
    const c = setup(true, true)
    try {
      expect(c.timers.size).toBe(1)
      const pause = c.carousel.querySelector('button.carousel-pause')!
      expect(pause.textContent).toContain('Pause')
      c.carousel.dispatchEvent(new c.window.FocusEvent('focusin', { bubbles: true }))
      expect(c.timers.size).toBe(0)
      expect(pause.textContent).toContain('Play')
      c.carousel.dispatchEvent(new c.window.FocusEvent('focusout', { bubbles: true }))
      expect(c.timers.size).toBe(0)
      pause.click()
      expect(c.timers.size).toBe(1)
      pause.click()
      expect(c.timers.size).toBe(0)
    } finally { await c.window.happyDOM.close() }
  })

  it('honors initial and changed reduced-motion preference without blocking manual slides', async () => {
    const c = setup(true, true, true)
    try {
      expect(c.timers.size).toBe(0)
      c.next()
      c.next()
      expect(c.track.style.transform).toBe('translateX(-100%)')
      expect(c.track.style.transition).toBe('none')
      c.reduce(false)
      expect(c.timers.size).toBe(0)
      c.carousel.querySelector('button.carousel-pause')!.click()
      expect(c.timers.size).toBe(1)
      c.reduce(true)
      expect(c.timers.size).toBe(0)
    } finally { await c.window.happyDOM.close() }
  })

  it('leaves text input arrows alone and removes clone focus targets and duplicate ids', async () => {
    const c = setup(true)
    try {
      const input = c.carousel.querySelector('.carousel-slide:not(.carousel-clone) input')!
      input.dispatchEvent(new c.window.KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }))
      expect(c.track.style.transform).toBe('translateX(-100%)')
      for (const clone of c.carousel.querySelectorAll('.carousel-clone')) {
        expect(clone.hasAttribute('inert')).toBe(true)
        expect(clone.getAttribute('aria-hidden')).toBe('true')
      }
      c.next()
      expect(input.closest('.carousel-slide')?.hasAttribute('inert')).toBe(true)
    } finally { await c.window.happyDOM.close() }
  })
})


it('a pointer click on Pause does not restart autoplay when focusing the button', async () => {
  const c = setup(true, true)
  try {
    const pause = c.carousel.querySelector('button.carousel-pause')!
    pause.dispatchEvent(new c.window.PointerEvent('pointerdown', { bubbles: true }))
    pause.focus()
    pause.click()
    expect(c.timers.size).toBe(0)
    expect(pause.textContent).toBe('Play')
  } finally { await c.window.happyDOM.close() }
})
