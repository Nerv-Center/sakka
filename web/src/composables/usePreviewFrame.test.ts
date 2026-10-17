import { describe, it, expect } from 'vitest'
import { buildPreviewDoc } from './usePreviewFrame'

describe('buildPreviewDoc', () => {
  it('initializes a preview even when opaque-origin storage is denied', () => {
    const html = buildPreviewDoc({ theme: 't', body: '' })
    const script = html.match(/<script>(.*?)<\/script>/s)![1]!
    expect(() => new Function('document', 'localStorage', script)(document, {
      getItem() { throw new DOMException('Opaque origin', 'SecurityError') },
    })).not.toThrow()
  })
  it('builds the doc shell with the theme stylesheet + theme-init + theme.js', () => {
    const html = buildPreviewDoc({ theme: 'vanilla-base', body: '<main>x</main>' })
    expect(html).toContain('<link rel="stylesheet" href="/static/themes/vanilla-base/style.css?v=')
    expect(html).toContain("setAttribute('data-theme'")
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
  it('without mode, the preview embeds the parent storage choice', () => {
    const html = buildPreviewDoc({ theme: 't', body: '' })
    expect(html).not.toContain("localStorage.getItem")
    // No authoritative override embedded.
    expect(html).toMatch(/var m\s*=\s*null/)
  })
  it('mode:"dark" forces the preview to render dark (authoritative, beats localStorage)', () => {
    const html = buildPreviewDoc({ theme: 't', body: '', mode: 'dark' })
    expect(html).toMatch(/var m\s*=\s*"dark"/)
    expect(html).toContain("setAttribute('data-theme'")
    // The parent supplies the fallback; opaque frames cannot read storage.
    expect(html).not.toContain("localStorage.getItem")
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
