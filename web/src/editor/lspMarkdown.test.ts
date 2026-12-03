import { describe, it, expect } from 'vitest'
import fc from 'fast-check'
// The same import codemirror-languageserver makes; Vite aliases it to ./lspMarkdown.
import { marked } from 'marked'
import { renderMarkdown } from './lspMarkdown'
import { parseSections } from './hoverTabs'

/** The shape of a tinymist 0.14 hover for a function: signature, docs, example, parameters. */
const TINYMIST_HOVER = [
  '```typc',
  'let pow(',
  '  base: int | float,',
  '  exponent: int | float,',
  ') -> int | float;',
  '```',
  '',
  '---',
  '',
  'Raises a value to some exponent, see [`calc.exp`](https://typst.app/docs/reference/foundations/calc/#functions-exp).',
  '_Note:_ the `exponent` must be positive for `int` bases.',
  '',
  '# Example',
  '```typ',
  '#calc.pow(2, 3)',
  '```',
  '',
  '# Positional Parameters',
  '',
  '## base',
  '',
  '```typc',
  'type: int | float',
  '```',
  '',
  'The base of the power.',
  '',
  '- `"latin-in-cjk"` covers all codepoints except for those which',
  '  are also in CJK',
  '    - nested `a < b`',
  '- second item',
].join('\n')

function dom(html: string): HTMLDivElement {
  const container = document.createElement('div')
  container.innerHTML = html
  return container
}

/** The protocol a browser uses for a link with this href on an https page; a link whose href it cannot parse goes nowhere. */
function protocolOf(href: string): string {
  try {
    return new URL(href, 'https://docs.example/').protocol
  } catch {
    return 'unparsable'
  }
}

const TAGS = new Set(['P', 'PRE', 'CODE', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'HR', 'UL', 'OL', 'LI', 'BLOCKQUOTE', 'EM', 'STRONG', 'A', 'BR'])
const ATTRIBUTES: Record<string, string[]> = { A: ['href', 'title'], CODE: ['class'], OL: ['start'] }

describe('LSP docs Markdown', () => {
  it('renders a tinymist hover as marked did', () => {
    expect(renderMarkdown(TINYMIST_HOVER)).toBe([
      '<pre><code class="language-typc">let pow(\n  base: int | float,\n  exponent: int | float,\n) -&gt; int | float;\n</code></pre>\n',
      '<hr>\n',
      '<p>Raises a value to some exponent, see <a href="https://typst.app/docs/reference/foundations/calc/#functions-exp"><code>calc.exp</code></a>.\n',
      '<em>Note:</em> the <code>exponent</code> must be positive for <code>int</code> bases.</p>\n',
      '<h1>Example</h1>\n',
      '<pre><code class="language-typ">#calc.pow(2, 3)\n</code></pre>\n',
      '<h1>Positional Parameters</h1>\n',
      '<h2>base</h2>\n',
      '<pre><code class="language-typc">type: int | float\n</code></pre>\n',
      '<p>The base of the power.</p>\n',
      '<ul>\n',
      '<li><code>&quot;latin-in-cjk&quot;</code> covers all codepoints except for those which\nare also in CJK',
      '<ul>\n<li>nested <code>a &lt; b</code></li>\n</ul>\n</li>\n',
      '<li>second item</li>\n',
      '</ul>\n',
    ].join(''))
  })

  it('gives the hover tabs a signature, docs, an example and parameters', () => {
    expect(parseSections(renderMarkdown(TINYMIST_HOVER))).toMatchObject({
      signature: expect.stringContaining('let pow('),
      description: expect.stringContaining('Raises a value'),
      examples: expect.stringContaining('#calc.pow(2, 3)'),
      params: expect.stringContaining('Positional Parameters'),
    })
  })

  it('shows HTML in hover docs as text', async () => {
    const doc = '/// Greets <img src="https://tracker.example/p.png"> <b>you</b> <script>alert(1)</script>\n\n<div onclick="x()">block</div>'
    const html = await marked.parse(doc)
    const rendered = dom(html)
    expect(rendered.querySelector('img, b, script, div')).toBeNull()
    expect(rendered.textContent).toContain('<img src="https://tracker.example/p.png">')
    expect(rendered.textContent).toContain('<script>alert(1)</script>')
    expect(rendered.textContent).toContain('<div onclick="x()">block</div>')
  })

  it('keeps links to http, https and mailto only', () => {
    const rendered = dom(renderMarkdown('[docs](https://typst.app) [mail](mailto:a@b.c) [run](javascript:alert(1)) [data](data:text/html,x)'))
    expect(Array.from(rendered.querySelectorAll('a'), a => a.getAttribute('href'))).toEqual(['https://typst.app', 'mailto:a@b.c'])
    expect(rendered.textContent?.trim()).toBe('docs mail run data')
  })

  it('turns images into links, so a tooltip loads nothing', () => {
    const rendered = dom(renderMarkdown('![logo](https://tracker.example/p.png)'))
    expect(rendered.querySelector('img')).toBeNull()
    expect(rendered.querySelector('a')?.getAttribute('href')).toBe('https://tracker.example/p.png')
  })

  it('keeps quotes in a link target inside its href', () => {
    const rendered = dom(renderMarkdown('[x](<https://e.com/" onmouseover="alert(1)>)'))
    const link = rendered.querySelector('a')!
    expect(link.getAttributeNames()).toEqual(['href'])
    expect(link.getAttribute('onmouseover')).toBeNull()
  })

  it('leaves underscores inside words alone and keeps character references', () => {
    expect(renderMarkdown('snake_case_name, _em_ and a &amp; b')).toBe('<p>snake_case_name, <em>em</em> and a &amp; b</p>\n')
  })

  it('produces only its own tags and attributes, whatever the input', () => {
    const markdownish = fc.array(fc.constantFrom(
      '<', '>', '"', "'", '&', '`', '``', '*', '**', '_', '[', ']', '(', ')', '![', '](', '!', '#', '-', '> ', '1. ', '    ',
      ' ', '\n', '\\', 'a', '<img src=x onerror=y>', '<script>', '&#115;', '&lt;', '\uE000', '\uE001', '0',
      '```typ:"x"\n', 'javascript:', 'java\tscript:', '<https://x>', 'mailto:a', 'https://x',
    ), { maxLength: 60 }).map(parts => parts.join(''))
    fc.assert(fc.property(markdownish, markdown => {
      for (const element of dom(renderMarkdown(markdown)).querySelectorAll('*')) {
        expect(TAGS.has(element.tagName)).toBe(true)
        for (const name of element.getAttributeNames()) expect(ATTRIBUTES[element.tagName] ?? []).toContain(name)
        const href = element.getAttribute('href')
        if (href !== null) expect(['http:', 'https:', 'mailto:', 'unparsable']).toContain(protocolOf(href))
      }
    }), { numRuns: 1000 })
  })

  it('reads a link title with an escaped quote and entities in a link target', () => {
    const link = dom(renderMarkdown('[x](https://e.com/?a=1&amp;b=2 "say \\"hi\\"")')).querySelector('a')!
    expect(link.getAttribute('href')).toBe('https://e.com/?a=1&b=2')
    expect(link.getAttribute('title')).toBe('say "hi"')
  })

  it('does not take text after an angle-bracket target as part of it', () => {
    expect(dom(renderMarkdown('[x](<a>b)')).querySelector('a')).toBeNull()
  })

  it('shows a link whose target cannot be encoded as its text', () => {
    expect(renderMarkdown('[x](\uD800)')).toBe('<p>x</p>\n')
  })

  it('nests emphasis and strong emphasis as marked does', () => {
    expect(renderMarkdown('***x*** and **a *b* c**')).toBe('<p><em><strong>x</strong></em> and <strong>a <em>b</em> c</strong></p>\n')
    expect(renderMarkdown('***x**')).toBe('<p>*<strong>x</strong></p>\n')
    expect(renderMarkdown('_a *b_ c*')).toBe('<p><em>a *b</em> c*</p>\n')
  })

  it('ends a line with a break at a backslash or two spaces, as marked does', () => {
    expect(renderMarkdown('a\\\nb  \nc')).toBe('<p>a<br>b<br>c</p>\n')
  })

  it('stops nesting block quotes and lists at a fixed depth instead of overflowing the stack', () => {
    expect(() => renderMarkdown('> '.repeat(20_000) + 'deep')).not.toThrow()
    expect(() => renderMarkdown('- '.repeat(20_000) + 'deep')).not.toThrow()
  })
})

describe('LSP docs Markdown on large input', () => {
  // A hover doc can come from another author's file, and rendering runs on the editor's main thread.
  const SIZE = 100_000
  it.each<[string, string]>([
    ['a heading with a long run of spaces', `# a${' '.repeat(SIZE)}b`],
    ['a line with a long run of spaces', `a${' '.repeat(SIZE)}b`],
    ['unclosed brackets', '['.repeat(SIZE)],
    ['unclosed brackets and backticks', '[`'.repeat(SIZE / 2)],
    ['nested link labels', `${'['.repeat(SIZE / 2)}${']'.repeat(SIZE / 2)}(x)`],
    ['unclosed underscore emphasis', ' _a'.repeat(SIZE / 3)],
    ['unclosed star emphasis', ' *a'.repeat(SIZE / 3)],
    ['unclosed strong emphasis', ' **a'.repeat(SIZE / 4)],
    ['backtick runs of growing length', Array.from({ length: 400 }, (_, n) => `${'`'.repeat(n + 1)}a`).join(' ').repeat(2)],
    ['unclosed link titles', '[a](x "'.repeat(SIZE / 7)],
  ])('renders %s in linear time', (_, markdown) => {
    const started = performance.now()
    renderMarkdown(markdown)
    expect(performance.now() - started).toBeLessThan(500)
  })
})
