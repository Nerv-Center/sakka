import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { Window } from 'happy-dom'
import { describe, expect, it } from 'vitest'

const source = readFileSync(resolve('../engine/scaffold/themes/vanilla-base/static/components.js'), 'utf8')
function setup(html: string, url = 'http://localhost/') {
  const window = new Window({ url, settings: { disableIframePageLoading: true } })
  const { document } = window
  document.body.innerHTML = html
  runInNewContext(source, { window, document, navigator: window.navigator, setInterval: () => 0 })
  return { window, document }
}

describe('authored page interactions', () => {
  it('limits selection to the edited sidebar when section IDs repeat on the page', async () => {
    const window = new Window({ url: 'http://localhost/' })
    const messages: unknown[] = []
    const parent = { postMessage: (message: unknown) => messages.push(message) }
    window.document.body.innerHTML = '<div id="page"><section data-page-section="links"><p>Page links</p></section></div><div id="sidebar"><section data-page-section="links"><p>Sidebar links</p></section></div><script data-editor-root="sidebar"></script>'
    Object.defineProperty(window.document, 'currentScript', { value: window.document.querySelector('script') })
    const bridge = readFileSync(resolve('../engine/crates/sakka-content/src/render/pages/section_page/preview.js'), 'utf8').replace('TEST_INTERACTION', 'false')
    try {
      runInNewContext(bridge, { window, document: window.document, parent })
      window.document.querySelector('#page p')!.click()
      expect(messages).toEqual([])
      window.document.querySelector('#sidebar p')!.click()
      expect(messages).toEqual([{ type: 'sakka:page-section', id: 'links' }])
    } finally { await window.happyDOM.close() }
  })
  it('keeps native preview controls interactive without switching back to the inspector', async () => {
    const window = new Window({ url: 'http://localhost/' })
    const messages: unknown[] = []
    const parent = { postMessage: (message: unknown) => messages.push(message) }
    window.document.body.innerHTML = '<section data-page-section="slides"><p>Profile</p><button type="button"><span>Next slide</span></button><a href="/elsewhere">Elsewhere</a></section>'
    const bridge = readFileSync(resolve('../engine/crates/sakka-content/src/render/pages/section_page/preview.js'), 'utf8').replace('TEST_INTERACTION', 'false')
    try {
      runInNewContext(bridge, { window, document: window.document, parent })
      window.document.querySelector('button span')!.dispatchEvent(new window.MouseEvent('click', { bubbles: true, cancelable: true }))
      expect(messages).toEqual([])
      window.document.querySelector('p')!.click()
      expect(messages).toEqual([{ type: 'sakka:page-section', id: 'slides' }])
      const navigation = new window.MouseEvent('click', { bubbles: true, cancelable: true })
      window.document.querySelector('a')!.dispatchEvent(navigation)
      expect(navigation.defaultPrevented).toBe(true)
    } finally { await window.happyDOM.close() }
  })

  it('navigates tab panels with arrows/Home/End and keeps nested tabs independent', async () => {
    const c = setup(`<div data-page-tabs><div role="tablist"><button role="tab" aria-controls="a">A</button><button role="tab" aria-controls="b">B</button></div>
      <div id="a" role="tabpanel"><div data-page-tabs><div role="tablist"><button role="tab" aria-controls="nested">Nested</button></div><div id="nested" role="tabpanel">Nested body</div></div></div>
      <div id="b" role="tabpanel">B body</div></div>`)
    try {
      const first = c.document.querySelector('button[aria-controls="a"]')!
      const second = c.document.querySelector('button[aria-controls="b"]')!
      expect(c.document.getElementById('b')!.hidden).toBe(true)
      first.dispatchEvent(new c.window.KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }))
      expect(c.document.getElementById('b')!.hidden).toBe(false)
      expect(second.getAttribute('aria-selected')).toBe('true')
      expect(c.document.activeElement).toBe(second)
      expect(first.tabIndex).toBe(-1)
      second.dispatchEvent(new c.window.KeyboardEvent('keydown', { key: 'Home', bubbles: true }))
      expect(c.document.activeElement).toBe(first)
      expect(c.document.getElementById('nested')!.hidden).toBe(false)
    } finally { await c.window.happyDOM.close() }
  })

  it('loads a provider only after activation and removes it on Close with focus restored', async () => {
    const c = setup('<div class="page-video" data-video-url="https://www.youtube-nocookie.com/embed/abcdefghijk" data-video-remote="true" data-video-presentation="overlay" data-video-title="Trailer"><button class="page-video-open">Play video</button></div>')
    try {
      const trigger = c.document.querySelector('button')!
      expect(c.document.querySelector('iframe')).toBeNull()
      trigger.click()
      expect(c.document.querySelector('iframe')?.src).toBe('https://www.youtube-nocookie.com/embed/abcdefghijk?autoplay=1')
      const dialog = c.document.querySelector('dialog')!
      expect(dialog.open).toBe(true)
      expect(dialog.getAttribute('aria-label')).toBe('Trailer')
      dialog.querySelector('button')!.click()
      expect(c.document.querySelector('iframe')).toBeNull()
      expect(c.document.activeElement).toBe(trigger)
    } finally { await c.window.happyDOM.close() }
  })

  it('ignores unsupported player URLs even if markup is injected outside the validated renderer', async () => {
    const c = setup('<div class="page-video" data-video-url="https://evil.test/embed/abcdefghijk" data-video-remote="true" data-video-presentation="overlay"><button class="page-video-open">Play video</button></div>')
    try {
      c.document.querySelector('button')!.click()
      expect(c.document.querySelector('iframe')).toBeNull()
    } finally { await c.window.happyDOM.close() }
  })

  it.each([
    ['/media/clip.mp4', 'https://site.example/', true],
    ['https://cdn.example/files/clip.mp4', 'https://site.example/', true],
    ['https://cdn.example/files/clip.mp4', 'http://site.example/', true],
    ['http://cdn.example/files/clip.mp4', 'http://site.example/', true],
    ['http://cdn.example/files/clip.mp4', 'https://site.example/', false],
  ])('plays a video file at %s on %s: %s', async (url, page, plays) => {
    const c = setup(`<div class="page-video" data-video-url="${url}" data-video-presentation="overlay"><button class="page-video-open">Play video</button></div>`, page)
    try {
      c.document.querySelector('button')!.click()
      expect(c.document.querySelector('video') !== null).toBe(plays)
    } finally { await c.window.happyDOM.close() }
  })

  const videoMarkup = (object: string, open: string) =>
    `<div class="${object}" data-video-url="https://www.youtube-nocookie.com/embed/abcdefghijk" data-video-remote="true" data-video-presentation="overlay"><button class="${open}">Play video</button></div>`
  it.each([
    ['legacy', 'page-video', 'page-video-open'],
    ['standard', 'sakka-video', 'sakka-video-open'],
  ])('opens a page video from %s classes and names the dialog parts both ways', async (_name, object, open) => {
    const c = setup(videoMarkup(object, open))
    try {
      c.document.querySelector('button')!.click()
      expect(c.document.querySelector('iframe')).not.toBeNull()
      const dialog = c.document.querySelector('dialog')!
      expect(dialog.className).toBe('page-video-dialog sakka-video-dialog')
      expect(dialog.querySelector('button')!.className).toBe('page-video-close sakka-video-close')
    } finally { await c.window.happyDOM.close() }
  })

  const spoilerMarkup = (c: { root: string; toggle: string; wrap: string; body: string; btn: string; label: string }) =>
    `<div class="${c.root}" data-labels='{"en":"Show"}'><input type="checkbox" id="s" class="${c.toggle}"><div class="${c.wrap}"><div class="sp-blur"><div class="${c.body}">Hidden</div></div><label for="s" class="${c.btn}"><span class="${c.label}">x</span></label></div></div>`
  it.each([
    ['legacy', { root: 'sakka-spoiler', toggle: 'sp-toggle', wrap: 'sp-wrap', body: 'sp-body', btn: 'sp-btn', label: 'sp-btn-label' }],
    ['standard', { root: 'sakka-spoiler', toggle: 'sakka-spoiler-toggle', wrap: 'sakka-spoiler-wrap', body: 'sakka-spoiler-body', btn: 'sakka-spoiler-button', label: 'sakka-spoiler-button-label' }],
  ])('enhances a spoiler from %s classes', async (_name, classes) => {
    const c = setup(spoilerMarkup(classes))
    try {
      const button = c.document.querySelector('label')!
      expect(button.getAttribute('role')).toBe('button')
      expect(button.querySelector('span')!.textContent).toBe('Show')
      const toggle = c.document.querySelector('input')!
      toggle.checked = true
      c.document.querySelector<HTMLElement>(`.${classes.body}`)!.click()
      expect(toggle.checked).toBe(false)
    } finally { await c.window.happyDOM.close() }
  })

  it.each([
    ['legacy', 'sp-redacted'],
    ['standard', 'sakka-spoiler-redacted'],
  ])('toggles a redacted span from %s classes', async (_name, redacted) => {
    const c = setup(`<span class="${redacted}"><span>Secret</span></span>`)
    try {
      const span = c.document.querySelector('span')!
      expect(span.getAttribute('role')).toBe('button')
      expect(span.getAttribute('aria-pressed')).toBe('false')
      span.click()
      expect(span.classList.contains('revealed')).toBe(true)
      expect(span.getAttribute('aria-pressed')).toBe('true')
      span.click()
      expect(span.classList.contains('revealed')).toBe(false)
      expect(span.getAttribute('aria-pressed')).toBe('false')
    } finally { await c.window.happyDOM.close() }
  })

  it.each([
    ['legacy', { after: 'compare-after', handle: 'compare-handle', before: 'compare-before', play: 'compare-play' }],
    ['standard', { after: 'sakka-compare-after', handle: 'sakka-compare-handle', before: 'sakka-compare-before', play: 'sakka-compare-play' }],
  ])('moves a compare slider from %s classes', async (_name, classes) => {
    const c = setup(`<div class="sakka-compare" data-position="30"><img class="${classes.before}" alt=""><div class="${classes.after}"><img alt=""></div><button class="${classes.play}"></button><div class="${classes.handle}" tabindex="0"></div></div>`)
    try {
      const handle = c.document.querySelector<HTMLElement>(`.${classes.handle}`)!
      expect(handle.getAttribute('aria-valuenow')).toBe('30')
      handle.dispatchEvent(new c.window.KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }))
      expect(handle.getAttribute('aria-valuenow')).toBe('35')
      expect(c.document.querySelector('button')!.style.display).toBe('none')
    } finally { await c.window.happyDOM.close() }
  })

  it.each([
    ['legacy', { after: 'compare-after', handle: 'compare-handle', before: 'compare-before', play: 'compare-play' }],
    ['standard', { after: 'sakka-compare-after', handle: 'sakka-compare-handle', before: 'sakka-compare-before', play: 'sakka-compare-play' }],
  ])('plays both compare videos from %s classes', async (_name, classes) => {
    const c = setup(`<div class="sakka-compare"><video class="${classes.before}"></video><div class="${classes.after}"><video></video></div><button class="${classes.play}"></button><div class="${classes.handle}" tabindex="0"></div></div>`)
    try {
      const play = c.document.querySelector('button')!
      expect(play.style.display).toBe('')
      play.click()
      expect(play.classList.contains('is-playing')).toBe(true)
      play.click()
      expect(play.classList.contains('is-playing')).toBe(false)
    } finally { await c.window.happyDOM.close() }
  })
})
