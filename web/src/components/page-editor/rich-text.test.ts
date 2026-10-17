import { describe, expect, it } from 'vitest'
import { readRichText, safeRichTextLink } from './rich-text'

describe('rich text input boundary', () => {
  it.each(['/news/', '#section-story', '../guide/', 'https://example.com/a?q=1', 'mailto:hello@example.com'])('accepts safe link %s', url => {
    expect(safeRichTextLink(url)).toBe(true)
  })
  it.each(['javascript:alert(1)', 'data:text/html,hi', '//evil.example', '/\\evil.example', 'https://user:pass@example.com', 'java\nscript:alert(1)', 'file:///C:/secret', 'https://example.com/\u0000x'])('rejects unsafe link %s', url => {
    expect(safeRichTextLink(url)).toBe(false)
  })
  it('preserves supported headings, lists, links and table spans', () => {
    const value = '<h3>About</h3><p>A <strong>bold</strong> <a href="/guide/">guide</a>.</p><ol start="3"><li>One</li><li>Two</li></ol><table><tbody><tr><th colspan="2">Heading</th></tr><tr><td>A</td><td>B</td></tr></tbody></table>'
    const result = readRichText(value)
    expect(result.unsupported).toBe(false)
    expect(result.html).toContain('colspan="2"')
    expect(result.html).toContain('start="3"')
    expect(result.html).toContain('href="/guide/"')
    expect(result.preview).not.toContain('href=')
    expect(result.preview).toContain('<strong>bold</strong>')
  })
  it('never inserts executable or loading elements into the preview', () => {
    const result = readRichText('<script>alert(1)</script><img src="https://evil.example/pixel" onerror="alert(2)"><svg><a href="javascript:alert(3)">bad</a></svg><p onclick="alert(4)">Safe <a href="javascript:alert(5)">link</a></p>')
    expect(result.unsupported).toBe(true)
    expect(result.preview).toBe('<p>Safe <span>link</span></p>')
    expect(result.html).not.toMatch(/script|onerror|onclick|javascript|img|svg/)
  })
  it('marks legacy classes and layouts unsupported without modifying the source', () => {
    const original = '<div class="custom-layout"><p style="color:red">Old text</p></div>'
    expect(readRichText(original).unsupported).toBe(true)
    expect(original).toBe('<div class="custom-layout"><p style="color:red">Old text</p></div>')
  })
})
