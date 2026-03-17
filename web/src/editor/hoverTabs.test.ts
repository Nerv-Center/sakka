// @vitest-environment happy-dom
import { describe, it, expect } from 'vitest'
import { parseSections, type Sections } from './hoverTabs'

/**
 * Regression tests for the tabbed hover tooltip parser.
 *
 * Bug: hover tooltips showed raw markdown instead of structured tabs.
 * Fix: parseSections splits tinymist hover HTML into signature/docs/examples/params.
 */

describe('parseSections', () => {
  it('extracts signature from first <pre> block', () => {
    const html = `<pre><code>let spoiler(body: any, style: str = "blur") = any;</code></pre>
    <hr>
    <p>Hide content behind a spoiler overlay.</p>`

    const result = parseSections(html)
    expect(result).not.toBeNull()
    expect(result!.signature).toContain('let spoiler')
    expect(result!.signature).toContain('style: str')
  })

  it('splits description from examples (pre blocks after signature)', () => {
    const html = `<pre><code>let align(alignment, content) = align;</code></pre>
    <hr>
    <p>Aligns content horizontally and vertically.</p>
    <pre><code>#align(center)[Hello]</code></pre>
    <p>More description after example.</p>`

    const result = parseSections(html)
    expect(result).not.toBeNull()
    expect(result!.description).toContain('Aligns content')
    expect(result!.examples).toContain('#align(center)')
    // The paragraph after the example should stay in description
    expect(result!.description).toContain('More description')
  })

  it('detects params section from headings containing "parameter"', () => {
    const html = `<pre><code>let media(src: str, width: auto) = content;</code></pre>
    <hr>
    <p>Embeds media content.</p>
    <h2>Positional Parameters</h2>
    <p><strong>src</strong>: the media path</p>
    <h2>Named Parameters</h2>
    <p><strong>width</strong>: display width</p>`

    const result = parseSections(html)
    expect(result).not.toBeNull()
    expect(result!.description).toContain('Embeds media')
    expect(result!.params).toContain('Positional Parameters')
    expect(result!.params).toContain('src')
    expect(result!.params).toContain('Named Parameters')
    expect(result!.params).toContain('width')
  })

  it('returns null for too-short content', () => {
    const result = parseSections('<p>Hi</p>')
    expect(result).toBeNull()
  })

  it('returns null for single-element content', () => {
    const result = parseSections('<pre><code>let x = 1</code></pre>')
    expect(result).toBeNull()
  })

  it('returns null when no parseable sections found', () => {
    // Just an <hr> — no description/examples/params
    const result = parseSections('<pre><code>let x = 1</code></pre><hr>')
    expect(result).toBeNull()
  })

  it('handles complete tinymist spoiler hover content', () => {
    const html = `<pre><code>let spoiler(
  body: any,
  bg: str = "",
  label: none = none,
  style: str = "blur",
) = any;</code></pre>
<hr>
<p>Hide content behind a spoiler overlay. Click to reveal, re-hideable.</p>
<pre><code>#spoiler[Snape kills Dumbledore.]</code></pre>
<pre><code>#spoiler(style: "mosaic")[#media("reveal.png")]</code></pre>
<p>Styles: "blur" (default) | "mosaic" | "censored" | "block" | "redacted"</p>
<h2>Positional Parameters</h2>
<p><strong>body</strong>: content to hide</p>
<h2>Named Parameters</h2>
<p><strong>bg</strong>: CSS background for block overlay</p>
<p><strong>style</strong>: visual style</p>`

    const result = parseSections(html)
    expect(result).not.toBeNull()
    expect(result!.signature).toContain('let spoiler')
    expect(result!.description).toContain('Hide content behind')
    expect(result!.description).toContain('Styles:')
    expect(result!.examples).toContain('#spoiler[Snape')
    expect(result!.examples).toContain('#spoiler(style: "mosaic")')
    expect(result!.params).toContain('Positional Parameters')
    expect(result!.params).toContain('Named Parameters')
    expect(result!.params).toContain('body')
    expect(result!.params).toContain('bg')
  })

  it('skips <hr> between signature and description', () => {
    const html = `<pre><code>let x(a: int) = int;</code></pre>
    <hr>
    <p>Description here.</p>`

    const result = parseSections(html)
    expect(result).not.toBeNull()
    // The <hr> should not appear in description
    expect(result!.description).not.toContain('<hr')
  })
})
