import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { Window } from 'happy-dom'
import { expect, it, vi } from 'vitest'

const staticRoot = '../engine/scaffold/themes/vanilla-base/static/'
const script = readFileSync(resolve(staticRoot, 'reader.js'), 'utf8')
const css = readFileSync(resolve(staticRoot, 'page-controls.css'), 'utf8')

async function toolbar(width: number, authenticated = true, mode = 'strip', request?: (url: string, init?: RequestInit) => Promise<Response>) {
  const window = new Window({ url: 'http://localhost/', width })
  const { document } = window
  document.head.innerHTML = '<meta name="sakka-edit" content="example/general/hello-world">'
  const style = document.createElement('style')
  // Imported themes can have their own reset and no Sakka design tokens.
  style.textContent = 'a { color: purple; } button { color: black; width: 80%; box-shadow: 0 5px #ccc; text-transform: uppercase; } * { box-sizing: content-box; }' + css
  document.head.appendChild(style)
  window.localStorage.setItem('reader-settings', JSON.stringify({ 'bar-style': mode }))
  runInNewContext(script, {
    window, document, localStorage: window.localStorage,
    fetch: request ?? (async () => ({ ok: authenticated, json: async () => ({ username: 'editor' }) })),
    setTimeout: (callback: () => void, delay: number) => setTimeout(callback, delay),
  })
  await new Promise(resolve => setTimeout(resolve, 0))
  return window
}

it.each(['succeeded', 'failed'])('waits for the real rebuild result before showing %s', async status => {
  const requests: string[] = []
  const window = await toolbar(390, true, 'strip', async (url, init) => {
    if (!url.startsWith('/api/build')) return new Response(JSON.stringify({ username: 'editor' }))
    requests.push(`${init?.method ?? 'GET'} ${url}`)
    return new Response(JSON.stringify(init?.method === 'POST'
      ? { id: 'build-one', status: 'queued', result: null, error: null }
      : { id: 'build-one', status, result: status === 'succeeded' ? { theme_exclusions: [], invalid_publish_times: [] } : null, error: status === 'failed' ? 'Build failed.' : null }), { status: init?.method === 'POST' ? 202 : 200 })
  })
  vi.useFakeTimers()
  try {
    const button = window.document.querySelector<HTMLButtonElement>('.sakka-bar-rebuild')!
    button.click()
    await vi.advanceTimersByTimeAsync(0)
    expect(button.textContent).toBe('Building…')
    expect(button.disabled).toBe(true)
    await vi.advanceTimersByTimeAsync(1000)
    expect(button.textContent).toBe(status === 'succeeded' ? 'Done' : 'Failed')
    expect(requests).toEqual(['POST /api/build', 'GET /api/build/build-one'])
    await vi.advanceTimersByTimeAsync(2000)
    expect(button.disabled).toBe(false)
  } finally { vi.useRealTimers(); await window.happyDOM.close() }
})

it.each([320, 390, 640, 1280])('keeps authenticated actions in one row at %ipx without theme tokens', async width => {
  const window = await toolbar(width)
  try {
    const { document } = window
    const style = (selector: string) => window.getComputedStyle(document.querySelector(selector)!)
    expect(style('#sakka-strip-admin-slot').display).toBe('flex')
    expect(style('#sakka-strip-admin-slot').overflowX).toBe('auto')
    expect(style('.sakka-bar--strip').zIndex).toBe('9999')
    expect(style('.sakka-bar-brand').color).not.toBe('purple')
    expect(style('.sakka-bar-reader-panel').boxSizing).toBe('border-box')
    if (width < 768) {
      expect(style('.sakka-bar--strip').height).toBe('44px')
      expect(style('.sakka-bar-reader-btn').minHeight).toBe('44px')
      expect(style('.sakka-bar-reader-toggle button').height).toBe('44px')
    } else {
      expect(style('.sakka-bar--strip').height).toBe('28px')
    }
    const panel = document.querySelector('.sakka-bar-reader-panel')!
    document.querySelector<HTMLElement>('.sakka-bar-reader-btn')!.click()
    expect(panel.classList.contains('open')).toBe(true)
    document.querySelector<HTMLElement>('.sakka-bar-backdrop')!.click()
    expect(panel.classList.contains('open')).toBe(false)
  } finally { await window.happyDOM.close() }
})

it.each([390, 1280])('isolates reader button sizing and decoration from imported theme rules at %ipx', async width => {
  const window = await toolbar(width)
  try {
    for (const selector of ['.sakka-bar-rebuild', '.sakka-bar-reader-btn']) {
      const style = window.getComputedStyle(window.document.querySelector(selector)!)
      expect(style.width).toBe('auto')
      expect(style.boxShadow).toBe('none')
      expect(style.textTransform).toBe('none')
    }
  } finally { await window.happyDOM.close() }
})

it('does not reserve toolbar space for signed-out custom pages', async () => {
  const window = await toolbar(390, false)
  try {
    expect(window.document.querySelector('.sakka-bar')!.hasAttribute('hidden')).toBe(true)
    expect(window.getComputedStyle(window.document.body).paddingTop).not.toBe('28px')
    expect(window.getComputedStyle(window.document.body).paddingTop).not.toBe('44px')
  } finally { await window.happyDOM.close() }
})

it('keeps the desktop floating controls usable without theme tokens', async () => {
  const window = await toolbar(1280, true, 'floating')
  try {
    const { document } = window
    expect(window.getComputedStyle(document.querySelector('.sakka-bar--floating')!).zIndex).toBe('9999')
    document.querySelector<HTMLElement>('.sakka-bar-toggle')!.click()
    expect(document.querySelector('.sakka-bar-panel')!.classList.contains('open')).toBe(true)
    document.body.click()
    expect(document.querySelector('.sakka-bar-panel')!.classList.contains('open')).toBe(false)
  } finally { await window.happyDOM.close() }
})

it.each([[390, 'strip'], [1280, 'floating']] as const)('excludes closed settings from keyboard focus and closes with Escape at %ipx', async (width, mode) => {
  const window = await toolbar(width, true, mode)
  try {
    const { document } = window
    const button = document.querySelector<HTMLElement>(mode === 'strip' ? '.sakka-bar-reader-btn' : '.sakka-bar-toggle')!
    const panel = document.querySelector<HTMLElement>(mode === 'strip' ? '.sakka-bar-reader-panel' : '.sakka-bar-panel')!
    expect(panel.hasAttribute('inert')).toBe(true)
    button.click()
    expect(panel.hasAttribute('inert')).toBe(false)
    expect(button.getAttribute('aria-expanded')).toBe('true')
    panel.querySelector<HTMLElement>('button')!.focus()
    document.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    expect(panel.classList.contains('open')).toBe(false)
    expect(panel.hasAttribute('inert')).toBe(true)
    expect(button.getAttribute('aria-expanded')).toBe('false')
    expect(document.activeElement).toBe(button)
  } finally { await window.happyDOM.close() }
})

it('dismisses the mobile settings sheet by swiping its handle', async () => {
  const window = await toolbar(390)
  try {
    const { document } = window
    document.querySelector<HTMLElement>('.sakka-bar-reader-btn')!.click()
    const handle = document.querySelector('.sakka-bar-sheet-handle')!
    for (const [type, y] of [['touchstart', 20], ['touchmove', 130], ['touchend', 130]] as const) {
      const event = new window.Event(type, { bubbles: true })
      Object.defineProperty(event, 'touches', { value: [{ clientY: y }] })
      handle.dispatchEvent(event)
    }
    expect(document.querySelector('.sakka-bar-reader-panel')!.classList.contains('open')).toBe(false)
  } finally { await window.happyDOM.close() }
})

async function readerOn(content: string) {
  const window = new Window({ url: 'http://localhost/', width: 1280 })
  window.document.body.innerHTML = content
  runInNewContext(script, {
    window, document: window.document, localStorage: window.localStorage,
    fetch: async () => ({ ok: false, json: async () => ({}) }),
    setTimeout: (callback: () => void, delay: number) => setTimeout(callback, delay),
    requestAnimationFrame: (callback: () => void) => setTimeout(callback, 0),
  })
  await new Promise(resolve => setTimeout(resolve, 0))
  return window
}

const TOC = (cls: string) => `<nav class="${cls}"><ul><li><a href="#one">One</a></li></ul></nav>`

it.each([
  ['a page builder page', '<article class="page"><div class="page-content"><div class="section-page"><section class="page-section"><div class="page-prose sakka-prose"><h2 id="one">One</h2></div></section></div></div></article>'],
  ['a plain page', '<article class="page"><div class="page-content sakka-prose"><h2 id="one">One</h2></div></article>'],
])('gives %s the site controls and no scroll spy on its prose', async (_name, content) => {
  const window = await readerOn(content + TOC('toc-float sakka-toc'))
  try {
    expect(window.document.querySelector('.sakka-bar--reader')).toBeNull()
    expect(window.document.querySelector('.sakka-toc a.active')).toBeNull()
  } finally { await window.happyDOM.close() }
})

it.each([
  ['legacy', '<article class="post"><div class="post-body"><h2 id="one">One</h2></div></article>', 'toc-float'],
  ['standard', '<article class="sakka-post"><div class="sakka-prose"><h2 id="one">One</h2></div></article>', 'sakka-toc'],
  ['legacy and standard', '<article class="post sakka-post"><div class="post-body sakka-prose"><h2 id="one">One</h2></div></article>', 'toc-float sakka-toc'],
])('finds the post body and the table of contents by their %s names', async (_name, content, tocClass) => {
  const window = await readerOn(content + TOC(tocClass))
  try {
    expect(window.document.querySelector('.sakka-bar--reader')).not.toBeNull()
    expect(window.document.querySelector('nav a.active')?.getAttribute('href')).toBe('#one')
  } finally { await window.happyDOM.close() }
})
