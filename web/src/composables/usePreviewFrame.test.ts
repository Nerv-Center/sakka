import { describe, it, expect, vi, beforeEach } from 'vitest'
import { ref } from 'vue'
import { buildPreviewDoc, usePreviewFrame } from './usePreviewFrame'

describe('buildPreviewDoc', () => {
  it('builds the doc shell with the theme stylesheet + theme-init + theme.js', () => {
    const html = buildPreviewDoc({ theme: 'vanilla-base', body: '<main>x</main>' })
    expect(html).toContain('<link rel="stylesheet" href="/static/themes/vanilla-base/style.css?v=')
    expect(html).toContain("localStorage.getItem('theme')")        // theme-init
    expect(html).toContain('<script src="/static/themes/vanilla-base/theme.js?v=')
    expect(html).toContain('<main>x</main>')
  })
  it('honors bodyClass, headExtra, and themeJs=false', () => {
    const html = buildPreviewDoc({ theme: 't', body: 'b', bodyClass: 'page-home', headExtra: '<style>.x{}</style>', themeJs: false })
    expect(html).toContain('<body class="page-home">')
    expect(html).toContain('<style>.x{}</style>')
    expect(html).not.toContain('theme.js')
  })
})

describe('usePreviewFrame', () => {
  beforeEach(() => { vi.restoreAllMocks() })
  it('POSTs the doc and points the BACK iframe at the token URL', async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true, json: async () => ({ token: 'TK' }) })))
    const { render } = usePreviewFrame({ a, b })
    await render({ theme: 't', body: 'b' })
    // front starts 'A', so the BACK iframe (b) receives the src
    expect(b.value!.src).toContain('/api/preview/html/TK')
  })
  it('falls back to a blob URL when the POST fails', async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('down') }))
    vi.stubGlobal('URL', { ...URL, createObjectURL: vi.fn(() => 'blob:x') })
    const { render } = usePreviewFrame({ a, b })
    await render({ theme: 't', body: 'b' })
    expect(b.value!.src).toContain('blob:x')
  })
})
