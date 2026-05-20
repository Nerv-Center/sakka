import { describe, it, expect, beforeEach, afterEach } from 'vitest'
import { resolveWikilinksInDom, type SlugInfo } from './resolveWikilinksFrontend'

function mkInfo(slug: string, title: string, category = 'general'): SlugInfo {
  return { slug, title, category_slug: category }
}

function mkAnchor(slug: string, text: string): HTMLAnchorElement {
  const a = document.createElement('a')
  a.setAttribute('href', `__wikilink:${slug}`)
  a.className = 'wikilink'
  a.textContent = text
  return a
}

let root: HTMLElement

beforeEach(() => {
  root = document.createElement('div')
  document.body.appendChild(root)
})

afterEach(() => {
  document.body.removeChild(root)
})

describe('resolveWikilinksInDom', () => {
  it('resolved link with text === slug: text gets replaced with title', () => {
    root.appendChild(mkAnchor('goku', 'goku'))
    const known = new Map([['goku', mkInfo('goku', 'Goku — Saiyan Hero')]])

    resolveWikilinksInDom(root, known, 'myspace')

    const a = root.querySelector('a')!
    expect(a.getAttribute('href')).toBe('/admin/posts/myspace/general/goku')
    expect(a.textContent).toBe('Goku — Saiyan Hero')
    expect(a.classList.contains('wikilink-resolved')).toBe(true)
  })

  it('resolved link with custom text (text !== slug): text is preserved', () => {
    root.appendChild(mkAnchor('goku', 'The Hero'))
    const known = new Map([['goku', mkInfo('goku', 'Goku — Saiyan Hero')]])

    resolveWikilinksInDom(root, known, 'myspace')

    const a = root.querySelector('a')!
    expect(a.textContent).toBe('The Hero')
    expect(a.getAttribute('href')).toBe('/admin/posts/myspace/general/goku')
  })

  it('broken link: href = "#", class wikilink-broken, data-broken-slug set', () => {
    root.appendChild(mkAnchor('nonexistent', 'nonexistent'))
    const known = new Map<string, SlugInfo>()

    resolveWikilinksInDom(root, known, 'myspace')

    const a = root.querySelector('a')!
    expect(a.getAttribute('href')).toBe('#')
    expect(a.classList.contains('wikilink-broken')).toBe(true)
    expect(a.getAttribute('data-broken-slug')).toBe('nonexistent')
  })

  it('resolved link: class wikilink-resolved is set, wikilink-broken absent', () => {
    root.appendChild(mkAnchor('vegeta', 'vegeta'))
    const known = new Map([['vegeta', mkInfo('vegeta', 'Prince Vegeta', 'characters')]])

    resolveWikilinksInDom(root, known, 'space1')

    const a = root.querySelector('a')!
    expect(a.classList.contains('wikilink-resolved')).toBe(true)
    expect(a.classList.contains('wikilink-broken')).toBe(false)
    expect(a.getAttribute('data-broken-slug')).toBeNull()
  })

  it('mixed batch: 2 resolved + 1 broken in same root → all processed correctly', () => {
    const a1 = mkAnchor('alpha', 'alpha')
    const a2 = mkAnchor('beta', 'Custom Beta')
    const a3 = mkAnchor('missing', 'missing')
    root.appendChild(a1)
    root.appendChild(a2)
    root.appendChild(a3)
    const known = new Map([
      ['alpha', mkInfo('alpha', 'Alpha Title', 'wiki')],
      ['beta', mkInfo('beta', 'Beta Title', 'wiki')],
    ])

    resolveWikilinksInDom(root, known, 'sp')

    expect(a1.textContent).toBe('Alpha Title')
    expect(a1.getAttribute('href')).toBe('/admin/posts/sp/wiki/alpha')
    expect(a1.classList.contains('wikilink-resolved')).toBe(true)

    expect(a2.textContent).toBe('Custom Beta')
    expect(a2.getAttribute('href')).toBe('/admin/posts/sp/wiki/beta')
    expect(a2.classList.contains('wikilink-resolved')).toBe(true)

    expect(a3.getAttribute('href')).toBe('#')
    expect(a3.classList.contains('wikilink-broken')).toBe(true)
    expect(a3.getAttribute('data-broken-slug')).toBe('missing')
  })

  it('non-wikilink anchor (regular href) is left untouched', () => {
    const a = document.createElement('a')
    a.setAttribute('href', 'https://example.com')
    a.textContent = 'External'
    root.appendChild(a)
    const known = new Map<string, SlugInfo>()

    resolveWikilinksInDom(root, known, 'sp')

    expect(a.getAttribute('href')).toBe('https://example.com')
    expect(a.textContent).toBe('External')
    expect(a.classList.contains('wikilink-resolved')).toBe(false)
    expect(a.classList.contains('wikilink-broken')).toBe(false)
  })

  it('idempotent: running resolver twice gives same result', () => {
    root.appendChild(mkAnchor('goku', 'goku'))
    const known = new Map([['goku', mkInfo('goku', 'Goku — Hero')]])

    resolveWikilinksInDom(root, known, 'sp')
    resolveWikilinksInDom(root, known, 'sp')

    const a = root.querySelector('a')!
    // href should not double-resolve (the second run sees a real href, not __wikilink:)
    expect(a.getAttribute('href')).toBe('/admin/posts/sp/general/goku')
    expect(a.textContent).toBe('Goku — Hero')
    // Only one instance of each class
    const classes = [...a.classList]
    expect(classes.filter(c => c === 'wikilink-resolved').length).toBe(1)
    expect(classes.filter(c => c === 'wikilink-broken').length).toBe(0)
  })

  it('anchor with surrounding whitespace: trim-comparison still triggers title-replacement', () => {
    const a = mkAnchor('goku', '  goku  ')
    // textContent has surrounding spaces, but trimmed equals slug
    root.appendChild(a)
    const known = new Map([['goku', mkInfo('goku', 'Goku — Hero')]])

    resolveWikilinksInDom(root, known, 'sp')

    expect(root.querySelector('a')!.textContent).toBe('Goku — Hero')
  })

  it('wikilink-broken and wikilink-resolved are mutually exclusive across re-runs', () => {
    // First run: slug not in map → broken
    root.appendChild(mkAnchor('newslug', 'newslug'))
    const known = new Map<string, SlugInfo>()
    resolveWikilinksInDom(root, known, 'sp')

    const a = root.querySelector('a')!
    expect(a.classList.contains('wikilink-broken')).toBe(true)
    expect(a.classList.contains('wikilink-resolved')).toBe(false)

    // Now the slug exists — but the href is already '#' (not __wikilink:)
    // so we simulate a recompile that re-emits the placeholder
    a.setAttribute('href', '__wikilink:newslug')
    known.set('newslug', mkInfo('newslug', 'New Slug Title'))

    resolveWikilinksInDom(root, known, 'sp')

    expect(a.classList.contains('wikilink-resolved')).toBe(true)
    expect(a.classList.contains('wikilink-broken')).toBe(false)
    expect(a.getAttribute('data-broken-slug')).toBeNull()
  })

  it('URL includes correct space, category, and slug in path', () => {
    root.appendChild(mkAnchor('my-post', 'my-post'))
    const known = new Map([['my-post', mkInfo('my-post', 'My Post', 'tech-notes')]])

    resolveWikilinksInDom(root, known, 'research-space')

    expect(root.querySelector('a')!.getAttribute('href')).toBe(
      '/admin/posts/research-space/tech-notes/my-post',
    )
  })
})
