// The editor preview mounts compiled post HTML from any writer of the post
// into a shadow root on the admin origin, then enhanceComponents and
// resolveWikilinksInDom rewrite parts of it. Markup held in an attribute
// value or a linked post title must stay text through both: no img element
// may appear in the preview.
import { afterEach, describe, expect, it } from 'vitest'
import { mount, type VueWrapper } from '@vue/test-utils'
import { createMemoryHistory, createRouter } from 'vue-router'
import PreviewPane from './PreviewPane.vue'
import type { SlugInfo } from '@/editor/resolveWikilinksFrontend'

const router = createRouter({
  history: createMemoryHistory(),
  routes: [
    { path: '/', component: { template: '<div />' } },
    { path: '/write/:space/:category/:slug', component: { template: '<div />' } },
  ],
})
let wrapper: VueWrapper | undefined

function preview(html: string, slugInfo = new Map<string, SlugInfo>()) {
  wrapper = mount(PreviewPane, {
    attachTo: document.body,
    props: { html, mode: 'browse', slugInfo, spaceSlug: 'news' },
    global: { plugins: [router] },
  })
  return (wrapper.element as HTMLElement).shadowRoot!
}

afterEach(() => {
  wrapper?.unmount()
})

describe('editor preview of compiled post HTML', () => {
  it('keeps markup in a spoiler label attribute as text', () => {
    const root = preview(
      '<span class="sakka-spoiler" data-labels="<img src=x>"><span class="sp-btn-label">Reveal</span></span>',
    )
    expect(root.querySelector('img')).toBeNull()
  })

  it('keeps markup in a spoiler label as text after the label is applied', () => {
    const root = preview(
      `<span class="sakka-spoiler" data-labels='{"en":"<img src=x>"}'><span class="sp-btn-label">Reveal</span></span>`,
    )
    expect(root.querySelector('img')).toBeNull()
    expect(root.querySelector('.sp-btn-label')!.textContent).toBe('<img src=x>')
  })

  it('keeps markup in a linked post title as text', () => {
    const root = preview(
      '<p><a href="__wikilink:target">target</a></p>',
      new Map([['target', { slug: 'target', title: '<img src=x>', category_slug: 'general' }]]),
    )
    expect(root.querySelector('img')).toBeNull()
    expect(root.querySelector('a.wikilink-resolved')!.textContent).toBe('<img src=x>')
  })
})
