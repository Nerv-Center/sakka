import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { Window } from 'happy-dom'
import { expect, it, vi } from 'vitest'

const source = readFileSync(resolve('../engine/scaffold/themes/vanilla-base/static/components.js'), 'utf8')
it('suspends hidden video, preserves manual pause, respects motion changes and handles failure', async () => {
  const window = new Window({ url: 'http://localhost/' })
  const { document } = window
  document.body.innerHTML = '<div class="page-hero"><video class="page-hero-video" data-hero-autoplay="true"></video><button class="page-hero-video-toggle" hidden></button></div>'
  const video = document.querySelector('video')!
  const button = document.querySelector('button')!
  let intersect: (entries: { isIntersecting: boolean }[]) => void = () => {}
  const motion = new window.EventTarget() as EventTarget & { matches: boolean }
  motion.matches = false
  window.matchMedia = (() => motion) as typeof window.matchMedia
  let paused = true
  Object.defineProperty(video, 'paused', { get: () => paused })
  const play = vi.spyOn(video, 'play').mockImplementation(async () => { paused = false; video.dispatchEvent(new window.Event('play')) })
  vi.spyOn(video, 'pause').mockImplementation(() => { paused = true; video.dispatchEvent(new window.Event('pause')) })
  const disconnect = vi.fn()
  class Observer { constructor(callback: typeof intersect) { intersect = callback } observe() {} disconnect = disconnect }
  Object.defineProperty(window, 'IntersectionObserver', { value: Observer })
  try {
    runInNewContext(source, { window, document, navigator: window.navigator })
    expect(button.hidden).toBe(false)
    intersect([{ isIntersecting: true }]); await Promise.resolve()
    expect(play).toHaveBeenCalledTimes(1)
    expect(button.textContent).toBe('Pause background video')
    button.click()
    intersect([{ isIntersecting: false }]); intersect([{ isIntersecting: true }])
    motion.matches = true; motion.dispatchEvent(new window.Event('change'))
    motion.matches = false; motion.dispatchEvent(new window.Event('change'))
    expect(play).toHaveBeenCalledTimes(1)
    button.click(); await Promise.resolve()
    expect(play).toHaveBeenCalledTimes(2)
    motion.matches = true; motion.dispatchEvent(new window.Event('change'))
    expect(paused).toBe(true)
    expect(button.disabled).toBe(true)
    motion.matches = false; motion.dispatchEvent(new window.Event('change'))
    video.dispatchEvent(new window.Event('error'))
    expect(button.hidden).toBe(true)
    expect(paused).toBe(true)
    window.dispatchEvent(new window.Event('pagehide'))
    expect(disconnect).toHaveBeenCalled()
  } finally { await window.happyDOM.close() }
})
