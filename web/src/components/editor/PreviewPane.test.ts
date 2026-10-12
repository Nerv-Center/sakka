import { afterEach, describe, expect, it } from 'vitest'
import { mount, type VueWrapper } from '@vue/test-utils'
import { createMemoryHistory, createRouter } from 'vue-router'
import PreviewPane from './PreviewPane.vue'

let wrapper: VueWrapper | undefined
const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/', component: { template: '<div />' } }, { path: '/write/:space/:category/:slug', component: { template: '<div />' } }] })
function preview(html: string) {
  wrapper = mount(PreviewPane, {
    attachTo: document.body,
    props: { html, mode: 'browse' },
    global: { plugins: [router] },
  })
  return (wrapper.element as HTMLElement).shadowRoot!
}
afterEach(() => {
  wrapper?.unmount()
  document.body.style.cssText = ''
})

const table = `<h3>Quick Reference</h3><table class="sortable"><thead><tr><th>Command</th><th>Description</th></tr></thead><tbody>
<tr><td><code>sakka serve</code></td><td>Start server</td></tr>
<tr><td><code>sakka build</code></td><td>Build site</td></tr></tbody></table>`

describe('neutral editor preview', () => {
  it.each(['light', 'dark'])('keeps readable paper, code and tables inside a %s editor', (mode) => {
    document.body.style.cssText = `color-scheme:${mode};color:#eee;--admin-bg:#111;--admin-fg:#eee;--fg:#fff;--code-bg:#000`
    const root = preview(table)
    const page = root.querySelector<HTMLElement>('.preview-root')!
    expect(getComputedStyle(page).backgroundColor).toBe('#fff')
    expect(getComputedStyle(page).color).toBe('#222')
    expect(getComputedStyle(root.querySelector('th')!).backgroundColor).toBe('#f3f4f5')
    expect(getComputedStyle(root.querySelector('th')!).color).toBe('#222')
    expect(getComputedStyle(root.querySelector('code')!).color).toBe('#222')
    expect(root.querySelector('link')).toBeNull()
  })

  it('sorts tables and keeps neutral styling after replacing compiled content', async () => {
    const root = preview(table)
    root.querySelector<HTMLElement>('th')!.click()
    expect(root.querySelector('tbody td')!.textContent).toBe('sakka build')
    root.querySelector<HTMLElement>('th')!.click()
    expect(root.querySelector('tbody td')!.textContent).toBe('sakka serve')
    await wrapper!.setProps({ html: '<p>Updated</p>' + table })
    expect(getComputedStyle(root.querySelector('th')!).color).toBe('#222')
    root.querySelector<HTMLElement>('th')!.click()
    expect(root.querySelector('tbody td')!.textContent).toBe('sakka build')
  })

  it.each(['Enter', ' '])('conceals spoiler content and preserves keyboard reveal with %s', (key) => {
    const root = preview(`<div class="sakka-spoiler"><input type="checkbox" class="sp-toggle" id="spoiler">
<div class="sp-wrap"><div class="sp-blur"><div class="sp-body">Hidden answer</div></div>
<label for="spoiler" class="sp-btn"><span class="sp-btn-label">Reveal</span></label></div></div>`)
    const body = root.querySelector<HTMLElement>('.sp-body')!
    expect(getComputedStyle(body).filter).not.toBe('')
    expect(getComputedStyle(body).pointerEvents).toBe('none')
    const button = root.querySelector<HTMLElement>('.sp-btn')!
    button.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }))
    expect(button.getAttribute('aria-expanded')).toBe('true')
    expect(root.querySelector<HTMLInputElement>('.sp-toggle')!.checked).toBe(true)
    // Dynamic :checked CSS is verified in Chromium; Happy DOM retains the
    // concealed computed style even after the selector matches.
    expect(body.matches('.sp-toggle:checked ~ .sp-wrap .sp-blur > .sp-body')).toBe(true)
    body.click()
    expect(button.getAttribute('aria-expanded')).toBe('false')
    expect(root.querySelector<HTMLInputElement>('.sp-toggle')!.checked).toBe(false)
  })

  it('retains carousel structure and navigation without a theme stylesheet', () => {
    const root = preview(`<div class="sakka-carousel" data-loop="false"><div class="carousel-track">
<div class="carousel-slide">First</div><div class="carousel-slide">Second</div></div>
<button class="carousel-next">Next</button><div class="carousel-dots"></div></div>`)
    const track = root.querySelector<HTMLElement>('.carousel-track')!
    expect(getComputedStyle(track).display).toBe('flex')
    expect(getComputedStyle(root.querySelector('.carousel-slide')!).minWidth).toBe('100%')
    root.querySelector<HTMLElement>('.carousel-next')!.click()
    expect(track.style.transform).toBe('translateX(-100%)')
    expect(root.querySelectorAll('.carousel-dot')[1]!.classList.contains('carousel-dot-active')).toBe(true)
  })

  it('preserves the comparison overlay and keyboard adjustment', () => {
    const root = preview(`<div class="sakka-compare"><img class="compare-before" alt="Before">
<div class="compare-after"><img alt="After"></div><div class="compare-handle" tabindex="0"></div></div>`)
    const after = root.querySelector<HTMLElement>('.compare-after')!
    const handle = root.querySelector<HTMLElement>('.compare-handle')!
    expect(getComputedStyle(after).position).toBe('absolute')
    expect(handle.getAttribute('aria-valuenow')).toBe('50')
    handle.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }))
    expect(handle.getAttribute('aria-valuenow')).toBe('55')
    expect(after.style.clipPath).toBe('inset(0 45% 0 0)')
  })

  it('keeps pan and block modes available', async () => {
    const root = preview('<p data-src-block="0">Text</p><img data-media-line="4" alt="Photo">')
    await wrapper!.setProps({ mode: 'pan' })
    expect(wrapper!.element.classList.contains('pan-mode')).toBe(true)
    await wrapper!.setProps({ mode: 'block' })
    expect(wrapper!.element.classList.contains('pan-mode')).toBe(false)
    expect(root.querySelector<HTMLElement>('p')!.draggable).toBe(true)
    root.querySelector<HTMLElement>('img')!.click()
    expect(wrapper!.emitted('media-click')).toEqual([[4]])
  })
})
