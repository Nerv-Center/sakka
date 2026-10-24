import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { Window } from 'happy-dom'
import { expect, it, vi } from 'vitest'

const source = readFileSync(resolve('../engine/scaffold/themes/vanilla-base/static/highlight-cards.js'), 'utf8')

// The goo card markup partials/cards/card.html emits for a space with a video face.
const GOO_VIDEO_CARD =
  '<a class="space-card sakka-card space-card--goo" data-type="blog">' +
  '<span class="card-body" data-face="video"><video class="card-media" src="/media/v.mp4" loop muted playsinline></video></span>' +
  '</a>'

it('goo_card_video_gets_highlight', async () => {
  const window = new Window({ url: 'http://localhost/' })
  const { document } = window
  document.body.innerHTML = GOO_VIDEO_CARD
  const video = document.querySelector('video')!
  const play = vi.spyOn(video, 'play').mockImplementation(async () => {})
  const pause = vi.spyOn(video, 'pause').mockImplementation(() => {})
  const observed: Element[] = []
  let intersect: (entries: { target: Element; isIntersecting: boolean }[]) => void = () => {}
  class Observer {
    constructor(callback: typeof intersect) { intersect = callback }
    observe(el: Element) { observed.push(el) }
  }
  window.matchMedia = (() => ({ matches: false })) as unknown as typeof window.matchMedia
  Object.defineProperty(window, 'IntersectionObserver', { value: Observer })
  try {
    runInNewContext(source, { window, document, IntersectionObserver: Observer })
    expect(observed).toEqual([video])
    intersect([{ target: video, isIntersecting: true }])
    expect(play).toHaveBeenCalledTimes(1)
    intersect([{ target: video, isIntersecting: false }])
    expect(pause).toHaveBeenCalledTimes(1)
  } finally { await window.happyDOM.close() }
})
