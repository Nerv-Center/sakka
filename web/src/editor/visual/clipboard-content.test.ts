import { describe, expect, it, vi } from 'vitest'
import { isSafeLink, type InlineRun } from './clipboard'
import { parseClipboardContent, PASTE_LIMITS } from './clipboard-content'

const t = (text: string): InlineRun => ({ kind: 'text', text })
const br: InlineRun = { kind: 'break' }
const strong = (...children: InlineRun[]): InlineRun => ({ kind: 'strong', children })
const em = (...children: InlineRun[]): InlineRun => ({ kind: 'emphasis', children })
const link = (href: string, ...children: InlineRun[]): InlineRun => ({ kind: 'link', href, children })
const p = (...content: InlineRun[]) => ({ kind: 'paragraph', content })
const h = (level: 1 | 2 | 3, ...content: InlineRun[]) => ({ kind: 'heading', level, content })
const li = (ordered: boolean, ...content: InlineRun[]) => ({ kind: 'listItem', ordered, content })
const html = (value: string, text = 'fallback') => parseClipboardContent({ text, html: value }, 'formatted')
const limit = { kind: 'error', code: 'limit' }
const empty = { kind: 'error', code: 'empty' }

describe('clipboard content', () => {
  it('makes one paragraph per plain line and skips empty lines', () => {
    expect(parseClipboardContent({ text: 'a\r\n\r\nb\nc', html: '' }, 'formatted')).toEqual([p(t('a')), p(t('b')), p(t('c'))])
    expect(parseClipboardContent({ text: 'a\rb\n  \n c ', html: '' }, 'formatted')).toEqual([p(t('a')), p(t('b')), p(t(' c '))])
  })

  it('keeps headings, lists, bold, italic and links', () => {
    expect(html(
      '<h1>Title</h1><h2><b>Bold</b> sub</h2><h3>Three</h3><h5>Five</h5>' +
      '<ul><li>one</li><li><strong>two</strong></li></ul><ol><li>first</li></ol>' +
      '<p><i>it</i> and <em>em</em> <a href="https://example.com/a">link</a></p>',
    )).toEqual([
      h(1, t('Title')), h(2, strong(t('Bold')), t(' sub')), h(3, t('Three')), h(3, t('Five')),
      li(false, t('one')), li(false, strong(t('two'))), li(true, t('first')),
      p(em(t('it')), t(' and '), em(t('em')), t(' '), link('https://example.com/a', t('link'))),
    ])
  })

  it('reads Google Docs bold spans inside its normal-weight wrapper', () => {
    expect(html('<meta charset="utf-8"><b style="font-weight:normal" id="docs-internal-guid-1"><p><span style="font-weight:700">Bold</span><span style="font-weight:400"> plain</span></p></b>'))
      .toEqual([p(strong(t('Bold')), t(' plain'))])
  })

  it('drops Word office markup and empty paragraphs', () => {
    expect(html('<p class=MsoNormal>Text<o:p></o:p></p><p class=MsoNormal><o:p>&nbsp;</o:p></p>')).toEqual([p(t('Text'))])
  })

  it('drops colours, fonts, images and scripts', () => {
    expect(html(
      '<style>p { color: red }</style><p><span style="color:red;font-family:Arial">Red</span> <img src="x.png" alt="pic"> ' +
      '<script>alert(1)</script><font color="blue" face="Arial">blue</font></p>',
    )).toEqual([p(t('Red blue'))])
  })

  it('turns non-breaking spaces into spaces', () => {
    expect(html('<p>a&nbsp;&nbsp;b&nbsp;</p>')).toEqual([p(t('a b'))])
  })

  it('keeps the text of an unsafe link', () => {
    expect(html('<p><a href="javascript:x">click</a> <a>bare</a> <a href="/relative">rel</a></p>')).toEqual([p(t('click bare rel'))])
  })

  it('uses only the plain text in plain mode', () => {
    expect(parseClipboardContent({ text: 'one\ntwo', html: '<h1><b>other</b></h1>' }, 'plain')).toEqual([p(t('one')), p(t('two'))])
  })

  it('refuses input over 1 MiB', () => {
    expect(PASTE_LIMITS).toEqual({ maxInputBytes: 1048576, maxBlocks: 5000 })
    expect(Object.isFrozen(PASTE_LIMITS)).toBe(true)
    const over = 'a'.repeat(PASTE_LIMITS.maxInputBytes + 1)
    expect(parseClipboardContent({ text: over, html: '' }, 'formatted')).toEqual(limit)
    expect(parseClipboardContent({ text: over, html: '<p>small</p>' }, 'plain')).toEqual(limit)
    // 524289 two-byte characters are 1048578 UTF-8 bytes in fewer code units than the limit.
    expect(parseClipboardContent({ text: 'é'.repeat(524289), html: '' }, 'plain')).toEqual(limit)
    expect(html(`<p>${'a'.repeat(PASTE_LIMITS.maxInputBytes)}</p>`)).toEqual(limit)
  })

  it('reports content that yields no blocks as empty', () => {
    expect(parseClipboardContent({ text: '', html: '' }, 'formatted')).toEqual(empty)
    expect(parseClipboardContent({ text: ' \n\t', html: '' }, 'plain')).toEqual(empty)
    expect(html('<p> </p><img src="x.png">')).toEqual(empty)
  })

  it('uses the text when the HTML is blank', () => {
    expect(parseClipboardContent({ text: 'a', html: ' \n ' }, 'formatted')).toEqual([p(t('a'))])
  })
})

describe('clipboard content rulings', () => {
  it('splits the link check out of the table parser', () => {
    expect(isSafeLink('https://example.com/')).toBe(true)
    expect(isSafeLink('HTTP://example.com/a?b')).toBe(true)
    expect(isSafeLink('mailto:a@example.com')).toBe(true)
    expect(isSafeLink('javascript:alert(1)')).toBe(false)
    expect(isSafeLink('https://user:pw@example.com/')).toBe(false)
    expect(isSafeLink('/relative')).toBe(false)
    expect(isSafeLink('https://exa mple.com/')).toBe(false)
    expect(isSafeLink('https://example.com\\x')).toBe(false)
    expect(isSafeLink('https://example.com/\u0085')).toBe(false)
    expect(isSafeLink('')).toBe(false)
  })

  it('refuses oversized HTML even when the text is small', () => {
    expect(html(`<p>${'a'.repeat(PASTE_LIMITS.maxInputBytes)}</p>`, 'small')).toEqual(limit)
  })

  it('refuses more than 5000 blocks', () => {
    const lines = (count: number) => Array.from({ length: count }, (_, i) => `l${i}`).join('\n')
    expect(parseClipboardContent({ text: lines(5000), html: '' }, 'plain')).toHaveLength(5000)
    expect(parseClipboardContent({ text: lines(5001), html: '' }, 'plain')).toEqual(limit)
    expect(html('<p>x</p>'.repeat(5000))).toHaveLength(5000)
    expect(html('<p>x</p>'.repeat(5001))).toEqual(limit)
  })

  it('refuses elements nested deeper than 64 levels', () => {
    const nested = (depth: number) => '<span>'.repeat(depth) + 'x' + '</span>'.repeat(depth)
    expect(html(nested(64))).toEqual([p(t('x'))])
    expect(html(nested(65))).toEqual(limit)
  })

  it('drops breaks at the edges of a block and spaces around breaks', () => {
    expect(html('<p><br>a <br> b<br></p><p>c<br><br></p>')).toEqual([p(t('a'), br, t('b')), p(t('c'))])
    expect(html('<p><br></p><p>d</p>')).toEqual([p(t('d'))])
  })

  it('collapses whitespace across text and marks', () => {
    expect(html('<p>  a \n\t <b> b </b>  c\f </p>')).toEqual([p(t('a '), strong(t('b ')), t('c'))])
  })

  it('joins paragraphs inside a list item with a break', () => {
    expect(html('<ul><li><p>a</p>\n<p>b</p></li><li><div>c</div></li></ul>')).toEqual([li(false, t('a'), br, t('b')), li(false, t('c'))])
  })

  it('flattens a nested list and keeps each list kind', () => {
    expect(html('<ul><li>a<ol><li>b<ul><li>c</li></ul></li></ol></li><li>d</li></ul>'))
      .toEqual([li(false, t('a')), li(true, t('b')), li(false, t('c')), li(false, t('d'))])
  })

  it('reads a list item outside a list as a paragraph', () => {
    expect(html('<li>loose</li>')).toEqual([p(t('loose'))])
  })

  it('splits text around child blocks', () => {
    expect(html('<div>a<p>b</p>c</div>')).toEqual([p(t('a')), p(t('b')), p(t('c'))])
  })

  it('joins table cells with a space, one paragraph per row', () => {
    expect(html('<table><tr><td>a</td><td><p>b</p><p>c</p></td><td>d<br>e</td></tr><tr><th><b>f</b></th></tr></table>'))
      .toEqual([p(t('a b c d e')), p(strong(t('f')))])
  })

  it('lets a normal weight or style cancel only its own tag', () => {
    expect(html('<p><b style="font-weight:normal">a</b><strong style="font-weight: lighter">b</strong><b style="font-weight:400">c</b></p>')).toEqual([p(t('abc'))])
    expect(html('<p><strong>a<b style="font-weight:400">b</b><span style="font-weight:300">c</span></strong></p>')).toEqual([p(strong(t('abc')))])
    expect(html('<p><i style="font-style:normal">a</i><em>b<i style="FONT-STYLE: Normal">c</i></em></p>')).toEqual([p(t('a'), em(t('bc')))])
  })

  it('reads weight and style from the style attribute', () => {
    expect(html('<p><span style="font-weight:bold">a</span><span style="font-weight: 600 !important">b</span><span style="font-weight:500">c</span><span style="font-weight:bolder">d</span><span style="font-style:italic">e</span><span style="font-weight:700;font-weight:400">f</span></p>'))
      .toEqual([p(strong(t('ab')), t('cd'), em(t('e')), t('f'))])
    expect(html('<p><span style="font-family:&quot;a;font-weight:700&quot;">g</span></p>')).toEqual([p(t('g'))])
  })

  it('reads weight and style on block elements', () => {
    expect(html('<div style="font-weight:700">a</div><ul><li style="font-style:italic">b</li></ul>')).toEqual([p(strong(t('a'))), li(false, em(t('b')))])
  })

  it('drops a mark nested in the same mark', () => {
    expect(html('<p><b>a<strong>b</strong>c</b><b>d</b></p>')).toEqual([p(strong(t('abcd')))])
    expect(html('<p><i>a<span style="font-style:italic">b</span></i></p>')).toEqual([p(em(t('ab')))])
  })

  it('keeps only the text of a link inside a link', () => {
    // Chromium nests an `a` that sits in a table cell inside another `a`; happy-dom's parser moves it out,
    // so the nested tree is built directly in the template the parser creates.
    const create = document.createElement.bind(document)
    const spy = vi.spyOn(document, 'createElement').mockImplementation(((tag: string) => {
      const element = create(tag)
      if (tag === 'template') {
        Object.defineProperty(element, 'innerHTML', {
          set() {
            const outer = create('a')
            outer.setAttribute('href', 'https://a.example/')
            const inner = create('a')
            inner.setAttribute('href', 'https://b.example/')
            inner.append('y')
            outer.append('x ', inner)
            ;(element as HTMLTemplateElement).content.append(outer)
          },
        })
      }
      return element
    }) as typeof document.createElement)
    try {
      expect(html('<a>nested</a>')).toEqual([p(link('https://a.example/', t('x y')))])
    } finally {
      spy.mockRestore()
    }
  })

  it('drops o:p in any letter case', () => {
    expect(html('<p>a<O:P>b</O:P><o:P>c</o:P></p>')).toEqual([p(t('a'))])
  })

  it('drops media and form controls with their content', () => {
    expect(html('<p>a<button>b</button><select><option>c</option></select><textarea>d</textarea><svg><text>e</text></svg><video>f</video><object>g</object><canvas>h</canvas><iframe>i</iframe>j</p><title>t</title>'))
      .toEqual([p(t('aj'))])
  })

  it('keeps a break inside a mark and never wraps only breaks in one', () => {
    expect(html('<p><b>a<br>b</b></p><p>c<b><br></b>d</p>')).toEqual([p(strong(t('a'), br, t('b'))), p(t('c'), br, t('d'))])
  })
})
