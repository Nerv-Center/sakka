import { describe, it, expect } from 'vitest'
import { escHtml } from './esc'

describe('escHtml', () => {
  it('escapes single quotes so they cannot break out of a single-quoted CSS url()', () => {
    expect(escHtml("a'b")).toBe('a&#39;b')
  })

  it('still escapes the existing entity set', () => {
    expect(escHtml('&')).toBe('&amp;')
    expect(escHtml('<')).toBe('&lt;')
    expect(escHtml('>')).toBe('&gt;')
    expect(escHtml('"')).toBe('&quot;')
  })

  it('escapes a mix of all five special characters in one pass', () => {
    expect(escHtml(`&<>"'`)).toBe('&amp;&lt;&gt;&quot;&#39;')
  })

  it('returns an empty string for falsy input', () => {
    expect(escHtml(undefined)).toBe('')
    expect(escHtml(null)).toBe('')
    expect(escHtml('')).toBe('')
  })

  it('passes non-empty strings through unchanged when nothing needs escaping', () => {
    expect(escHtml('plain text')).toBe('plain text')
  })
})
