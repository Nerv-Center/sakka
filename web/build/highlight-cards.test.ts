import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { Window } from 'happy-dom'
import { expect, it, vi } from 'vitest'

const source = readFileSync(resolve('../engine/scaffold/themes/vanilla-base/static/highlight-cards.js'), 'utf8')

// The goo card markup partials/cards/card.html emitted at 2bad9e2c, before the
// standard classes: only the legacy names.
const LEGACY_GOO_VIDEO_CARD =
  '<a class="space-card sakka-card space-card--goo" data-type="blog">' +
  '<span class="card-body" data-face="video"><video class="card-media" src="/media/v.mp4" loop muted playsinline></video></span>' +
  '</a>'

// The same card with only the standard classes.
const STANDARD_GOO_VIDEO_CARD =
  '<a class="sakka-card sakka-card--goo" data-type="blog" data-face="video">' +
  '<span class="sakka-card-body" data-face="video"><video class="sakka-card-media" src="/media/v.mp4" loop muted playsinline></video></span>' +
  '</a>'

async function expectHighlight(markup: string) {
  const window = new Window({ url: 'http://localhost/' })
  const { document } = window
  document.body.innerHTML = markup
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
}

it('goo_card_video_gets_highlight', async () => {
  await expectHighlight(LEGACY_GOO_VIDEO_CARD)
})

it('goo_card_video_with_standard_classes_gets_highlight', async () => {
  await expectHighlight(STANDARD_GOO_VIDEO_CARD)
})
