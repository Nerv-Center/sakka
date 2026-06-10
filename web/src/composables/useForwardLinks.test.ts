import { describe, it, expect } from 'vitest'
import { ref } from 'vue'
import { useForwardLinks } from './useForwardLinks'

describe('useForwardLinks', () => {
  it('returns empty array for an empty body', () => {
    const body = ref('')
    const known = ref(new Set<string>())
    const { links } = useForwardLinks(body, known)
    expect(links.value).toEqual([])
  })

  it('extracts a single [[slug]] as resolved when in knownSlugs', () => {
    const body = ref('See [[rust-syntax]] for details.')
    const known = ref(new Set(['rust-syntax']))
    const { links } = useForwardLinks(body, known)
    expect(links.value).toEqual([{ slug: 'rust-syntax', resolved: true }])
  })

  it('extracts a single [[slug]] as unresolved when NOT in knownSlugs', () => {
    const body = ref('See [[missing-note]] for details.')
    const known = ref(new Set<string>())
    const { links } = useForwardLinks(body, known)
    expect(links.value).toEqual([{ slug: 'missing-note', resolved: false }])
  })

  it('deduplicates repeated [[slug]] — only one entry in output', () => {
    const body = ref('[[a]] and [[a]] again.')
    const known = ref(new Set<string>(['a']))
    const { links } = useForwardLinks(body, known)
    expect(links.value).toHaveLength(1)
    expect(links.value[0]!.slug).toBe('a')
  })

  it('extracts the slug part of [[slug|Display text]]', () => {
    const body = ref('[[rust-syntax|Rust Syntax Guide]]')
    const known = ref(new Set(['rust-syntax']))
    const { links } = useForwardLinks(body, known)
    expect(links.value).toEqual([{ slug: 'rust-syntax', resolved: true }])
  })

  it('trims whitespace inside [[ a ]]', () => {
    const body = ref('[[ a ]]')
    const known = ref(new Set(['a']))
    const { links } = useForwardLinks(body, known)
    expect(links.value).toEqual([{ slug: 'a', resolved: true }])
  })

  it('matches wikilinks even inside code-fence-like content (Phase 2 accepts all matches)', () => {
    const body = ref('```\n[[code-note]]\n```')
    const known = ref(new Set(['code-note']))
    const { links } = useForwardLinks(body, known)
    expect(links.value).toEqual([{ slug: 'code-note', resolved: true }])
  })

  it('recomputes when knownSlugs ref changes', () => {
    const body = ref('[[rust-syntax]]')
    const known = ref(new Set<string>())
    const { links } = useForwardLinks(body, known)

    // Initially unresolved
    expect(links.value[0]!.resolved).toBe(false)

    // After knownSlugs is updated
    known.value = new Set(['rust-syntax'])
    expect(links.value[0]!.resolved).toBe(true)
  })

  it('recomputes when body ref changes', () => {
    const body = ref('[[note-a]]')
    const known = ref(new Set<string>(['note-a', 'note-b']))
    const { links } = useForwardLinks(body, known)

    expect(links.value).toHaveLength(1)
    expect(links.value[0]!.slug).toBe('note-a')

    body.value = '[[note-a]] and [[note-b]]'
    expect(links.value).toHaveLength(2)
    expect(links.value[1]!.slug).toBe('note-b')
  })

  it('handles multiple distinct slugs in order of first appearance', () => {
    const body = ref('[[a]] then [[b]] then [[c]]')
    const known = ref(new Set(['a', 'c']))
    const { links } = useForwardLinks(body, known)
    expect(links.value).toEqual([
      { slug: 'a', resolved: true },
      { slug: 'b', resolved: false },
      { slug: 'c', resolved: true },
    ])
  })
})
