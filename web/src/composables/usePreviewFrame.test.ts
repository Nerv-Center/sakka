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

  // title escaping
  it('uses "Preview" as the default title', () => {
    const html = buildPreviewDoc({ theme: 't', body: '' })
    expect(html).toContain('<title>Preview</title>')
  })
  it('renders a custom title correctly', () => {
    const html = buildPreviewDoc({ theme: 't', body: '', title: 'My Space' })
    expect(html).toContain('<title>My Space</title>')
  })
  it('escapes a title that contains a </title> injection attempt', () => {
    const html = buildPreviewDoc({ theme: 't', body: '', title: '</title><base href="http://evil/">' })
    // the raw breakout string must NOT appear in the output
    expect(html).not.toContain('</title><base')
    // the < must be escaped
    expect(html).toContain('&lt;/title&gt;')
  })

  // mode: authoritative light/dark seed (preview follows the admin's mode)
  it('without mode, the preview seeds data-theme from localStorage (unchanged default)', () => {
    const html = buildPreviewDoc({ theme: 't', body: '' })
    expect(html).toContain("localStorage.getItem('theme')")
    // No authoritative override embedded.
    expect(html).toMatch(/var m\s*=\s*null/)
  })
  it('mode:"dark" forces the preview to render dark (authoritative, beats localStorage)', () => {
    const html = buildPreviewDoc({ theme: 't', body: '', mode: 'dark' })
    expect(html).toMatch(/var m\s*=\s*"dark"/)
    expect(html).toContain("setAttribute('data-theme'")
    // localStorage stays as the fallback path but the forced mode is what wins.
    expect(html).toContain("localStorage.getItem('theme')")
  })
  it('mode:"light" forces the preview to render light', () => {
    const html = buildPreviewDoc({ theme: 't', body: '', mode: 'light' })
    expect(html).toMatch(/var m\s*=\s*"light"/)
  })

  // bodyClass escaping
  it('escapes a bodyClass containing a " that would break out of the attribute', () => {
    const html = buildPreviewDoc({ theme: 't', body: '', bodyClass: 'a" onload="x' })
    expect(html).not.toContain('onload="x"')
    expect(html).toContain('&quot;')
  })

  // bodyAttrs: Record<string, string> — values are escaped, unescaped raw strings must not appear
  it('emits bodyAttrs on the body tag and escapes values containing "', () => {
    const html = buildPreviewDoc({
      theme: 't',
      body: '',
      bodyAttrs: { 'data-scope': 'a"x', 'data-density': 'comfy' },
    })
    expect(html).toContain('data-density="comfy"')
    expect(html).toContain('data-scope="a&quot;x"')
    expect(html).not.toContain('data-scope="a"x"')
  })
})

describe('usePreviewFrame', () => {
  beforeEach(() => { vi.restoreAllMocks() })
  it('POSTs the doc and points the BACK iframe at the token URL (after swap)', async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true, json: async () => ({ token: 'TK' }) })))
    const { render, frontIs } = usePreviewFrame({ a, b })
    const p = render({ theme: 't', body: 'b' })
    await new Promise<void>((r) => setTimeout(r, 0))   // flush the fetch chain → onload registered + src set
    expect(b.value!.src).toContain('/api/preview/html/TK')
    b.value!.onload!(new Event('load'))                // simulate the iframe finishing load
    await p
    expect(frontIs.value).toBe('B')                    // swapped: back (b) is now front
  })

  it('render resolves only AFTER the iframe swap completes', async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true, json: async () => ({ token: 'TK' }) })))
    const { render, frontIs } = usePreviewFrame({ a, b })
    let resolved = false
    const p = render({ theme: 't', body: 'b' }).then(() => { resolved = true })
    await new Promise<void>((r) => setTimeout(r, 0))
    expect(frontIs.value).toBe('A')                    // not swapped yet
    expect(resolved).toBe(false)                       // render still pending — awaiting load
    b.value!.onload!(new Event('load'))
    await p
    expect(resolved).toBe(true)
    expect(frontIs.value).toBe('B')
  })

  it('falls back to a blob URL when the POST fails', async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('down') }))
    vi.stubGlobal('URL', { ...URL, createObjectURL: vi.fn(() => 'blob:x') })
    const { render } = usePreviewFrame({ a, b })
    const p = render({ theme: 't', body: 'b' })
    await new Promise<void>((r) => setTimeout(r, 0))
    expect(b.value!.src).toContain('blob:x')
    b.value!.onload!(new Event('load'))
    await p
  })

  it('renderToken points the back iframe at the token URL and swaps on load', async () => {
    const a = ref(document.createElement('iframe'))
    const b = ref(document.createElement('iframe'))
    const { renderToken, frontIs } = usePreviewFrame({ a, b })
    const p = renderToken('TK')
    await new Promise<void>(r => setTimeout(r, 0))
    expect(b.value!.src).toContain('/api/preview/html/TK')
    b.value!.onload!(new Event('load'))
    await p
    expect(frontIs.value).toBe('B')
  })
})
