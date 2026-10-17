import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runInNewContext } from 'node:vm'
import { Window } from 'happy-dom'
import { describe, expect, it } from 'vitest'

const source = readFileSync(resolve('../engine/scaffold/themes/vanilla-base/static/components.js'), 'utf8')

describe('public figure lightbox', () => {
  it.each([
    'A "quoted" title with <brackets> and 東方',
    '"><span id="injected">Injected markup</span><img alt="',
  ])('keeps image alt text as text: %s', async (alt) => {
    const window = new Window({ url: 'http://localhost/' })
    try {
      const { document } = window
      const figure = document.createElement('figure')
      const image = document.createElement('img')
      image.src = '/media/cover.png'
      image.alt = alt
      figure.appendChild(image)
      document.body.appendChild(figure)
      runInNewContext(source, { window, document, navigator: window.navigator })

      image.click()

      const overlay = document.querySelector('.figure-lightbox')
      expect(overlay).not.toBeNull()
      expect(overlay?.querySelectorAll('img').length).toBe(1)
      expect(overlay?.querySelector('img')?.alt).toBe(alt)
      expect(overlay?.querySelector('img')?.src).toBe('http://localhost/media/cover.png')
      expect(document.getElementById('injected')).toBeNull()

      document.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Escape' }))
      expect(document.querySelector('.figure-lightbox')).toBeNull()
      image.click()
      document.querySelector<HTMLElement>('.figure-lightbox')?.click()
      expect(document.querySelector('.figure-lightbox')).toBeNull()
    } finally {
      await window.happyDOM.close()
    }
  })
})


describe('figure lightbox keyboard access', () => {
  it('opens a labelled modal, contains focus and restores it on Close and Escape', async () => {
    const window = new Window({ url: 'http://localhost/' })
    try {
      const { document } = window
      document.body.innerHTML = '<figure><img src="/cover.png" alt="Mountain shrine"></figure><a href="#after">After</a>'
      runInNewContext(source, { window, document, navigator: window.navigator })
      const trigger = document.querySelector('figure img')!
      expect(trigger.getAttribute('role')).toBe('button')
      expect(trigger.tabIndex).toBe(0)
      trigger.focus()
      trigger.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
      const dialog = document.querySelector('dialog.figure-lightbox')!
      expect(dialog.open).toBe(true)
      expect(dialog.getAttribute('aria-label')).toContain('Mountain shrine')
      const close = dialog.querySelector('button')!
      expect(close.textContent).toContain('Close')
      expect(document.activeElement).toBe(close)
      close.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Tab', bubbles: true }))
      expect(document.activeElement).toBe(close)
      close.click()
      expect(document.querySelector('dialog')).toBeNull()
      expect(document.activeElement).toBe(trigger)
      trigger.dispatchEvent(new window.KeyboardEvent('keydown', { key: ' ', bubbles: true }))
      document.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Escape' }))
      expect(document.querySelector('dialog')).toBeNull()
      expect(document.activeElement).toBe(trigger)
    } finally { await window.happyDOM.close() }
  })

  it('preserves linked images and allows only one image dialog', async () => {
    const window = new Window({ url: 'http://localhost/' })
    try {
      const { document } = window
      document.body.innerHTML = '<figure><a href="#destination"><img alt="Link" src="/link.png"></a><img alt="One" src="/one.png"><img alt="Two" src="/two.png"></figure>'
      runInNewContext(source, { window, document, navigator: window.navigator })
      const linked = document.querySelector('a img')!
      expect(linked.hasAttribute('tabindex')).toBe(false)
      linked.click()
      expect(document.querySelector('dialog')).toBeNull()
      document.querySelector('img[alt="One"]')!.click()
      document.querySelector('img[alt="Two"]')!.click()
      expect(document.querySelectorAll('dialog')).toHaveLength(1)
    } finally { await window.happyDOM.close() }
  })
})
