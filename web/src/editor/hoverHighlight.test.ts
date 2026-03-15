import { describe, it, expect } from 'vitest'
import fc from 'fast-check'
import { tokenize } from './hoverHighlight'

/** Extract the text content from a span, stripping HTML tags. */
function textOf(html: string): string {
  return html.replace(/<[^>]+>/g, '')
}

/** Check that a specific CSS class wraps the given text. */
function hasSpan(html: string, cls: string, text: string): boolean {
  return html.includes(`<span class="typ-${cls}">${text}</span>`)
}

describe('tokenize', () => {
  it('highlights keywords', () => {
    const html = tokenize('let x = 1')
    expect(hasSpan(html, 'keyword', 'let')).toBe(true)
  })

  it('highlights types', () => {
    const html = tokenize('src: str = "hello"')
    expect(hasSpan(html, 'type', 'str')).toBe(true)
  })

  it('highlights strings', () => {
    const html = tokenize('alt: "A scenic view"')
    expect(html).toContain('typ-string')
    expect(textOf(html)).toContain('A scenic view')
  })

  it('highlights numbers with units', () => {
    const html = tokenize('width: 100%')
    expect(html).toContain('typ-number')
  })

  it('highlights hash functions', () => {
    const html = tokenize('#media("photo.jpg")')
    expect(hasSpan(html, 'func', '#media')).toBe(true)
  })

  it('highlights hash keywords', () => {
    const html = tokenize('#import "sakka.typ": media')
    expect(hasSpan(html, 'keyword', '#import')).toBe(true)
  })

  it('highlights named parameters', () => {
    const html = tokenize('fit: "cover"')
    expect(hasSpan(html, 'param', 'fit')).toBe(true)
  })

  it('highlights function calls', () => {
    const html = tokenize('media("photo.jpg")')
    expect(hasSpan(html, 'func', 'media')).toBe(true)
  })

  it('highlights comments', () => {
    const html = tokenize('// basic\n#media("x")')
    expect(html).toContain('typ-comment')
    expect(textOf(html)).toContain('// basic')
  })

  it('highlights operators', () => {
    const html = tokenize('a = b')
    expect(hasSpan(html, 'operator', '=')).toBe(true)
  })

  it('highlights punctuation', () => {
    const html = tokenize('f(x, y)')
    expect(hasSpan(html, 'punct', '(')).toBe(true)
    expect(hasSpan(html, 'punct', ',')).toBe(true)
  })

  it('handles the full signature block from tinymist', () => {
    const sig = 'let media(\n  src: any,\n  alt: str = "",\n) = any;'
    const html = tokenize(sig)
    expect(hasSpan(html, 'keyword', 'let')).toBe(true)
    expect(hasSpan(html, 'func', 'media')).toBe(true)
    expect(hasSpan(html, 'param', 'src')).toBe(true)
    expect(hasSpan(html, 'type', 'any')).toBe(true)
    expect(hasSpan(html, 'type', 'str')).toBe(true)
    expect(html).toContain('typ-string') // the ""
  })

  it('preserves whitespace', () => {
    const html = tokenize('  let x')
    expect(html.startsWith('  ')).toBe(true)
  })

  it('escapes HTML in output', () => {
    const html = tokenize('"<script>"')
    expect(html).not.toContain('<script>')
    expect(html).toContain('&lt;script&gt;')
  })

  // ── Property tests ────────────────────────────────────────────────

  it('prop: never produces unescaped < or > outside span tags', () => {
    fc.assert(fc.property(fc.string(), (s) => {
      const html = tokenize(s)
      // Strip our own span tags, then check no raw < > remain
      const stripped = html.replace(/<\/?span[^>]*>/g, '')
      expect(stripped).not.toMatch(/<(?!&)/)
    }))
  })

  it('prop: never throws on arbitrary input', () => {
    fc.assert(fc.property(fc.string(), (s) => {
      expect(() => tokenize(s)).not.toThrow()
    }))
  })

  it('prop: text content is preserved (no characters lost)', () => {
    fc.assert(fc.property(
      fc.stringMatching(/^[a-zA-Z0-9 ]+$/),
      (s) => {
        const html = tokenize(s)
        const text = html.replace(/<[^>]+>/g, '').replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>')
        // All original alphanumeric chars should be in the output
        for (const ch of s) {
          if (ch.trim()) expect(text).toContain(ch)
        }
      },
    ))
  })
})
