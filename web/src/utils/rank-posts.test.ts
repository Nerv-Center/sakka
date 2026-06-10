import { describe, it, expect } from 'vitest'
import { scorePost, rankPosts, rankPostsByTag } from './rank-posts'
import type { PostLight } from '@/api/types'

function note(slug: string, title: string, tags: string[] = []): PostLight {
  return { slug, title, category_slug: 'general', updated_at: 1000, tags, parent_category: null, parent_slug: null }
}

describe('scorePost', () => {
  it('returns 3 when slug starts with needle', () => {
    expect(scorePost(note('rust-syntax', 'Other Title'), 'rust')).toBe(3)
  })

  it('returns 2 when title starts with needle (and slug does not)', () => {
    expect(scorePost(note('my-note', 'Rust Syntax'), 'rust')).toBe(2)
  })

  it('returns 1 when slug contains needle but does not start with it', () => {
    expect(scorePost(note('my-rust-stuff', 'Other'), 'rust')).toBe(1)
  })

  it('returns 1 when title contains needle but does not start with it', () => {
    expect(scorePost(note('other-slug', 'My Rust Notes'), 'rust')).toBe(1)
  })

  it('returns 0 when neither slug nor title contains needle', () => {
    expect(scorePost(note('unrelated', 'Nothing'), 'rust')).toBe(0)
  })

  it('slug-prefix (3) beats title-prefix (2)', () => {
    const bySlug = scorePost(note('rust-notes', 'Other Title'), 'rust')
    const byTitle = scorePost(note('my-note', 'Rust Syntax'), 'rust')
    expect(bySlug).toBeGreaterThan(byTitle)
  })

  it('title-prefix (2) beats slug-substring (1)', () => {
    const byTitlePrefix = scorePost(note('my-note', 'Rust Syntax'), 'rust')
    const bySlugSub = scorePost(note('my-rust-thing', 'Other'), 'rust')
    expect(byTitlePrefix).toBeGreaterThan(bySlugSub)
  })
})

describe('rankPosts', () => {
  const posts = [
    note('rust-syntax', 'Rust Syntax Notes'),
    note('random-thoughts', 'Random Thoughts'),
    note('my-rust-stuff', 'Other Ideas'),
    note('unrelated', 'Nothing'),
    note('something', 'Rust Reference'),
  ]

  it('empty query returns all posts in original order', () => {
    const result = rankPosts(posts, '')
    expect(result.map(p => p.slug)).toEqual(posts.map(p => p.slug))
  })

  it('filters out posts with zero score', () => {
    const result = rankPosts(posts, 'rust')
    expect(result.every(p => p.slug !== 'unrelated')).toBe(true)
  })

  it('slug-prefix (3) ranks first', () => {
    const result = rankPosts(posts, 'rust')
    expect(result[0]!.slug).toBe('rust-syntax')
  })

  it('title-prefix (2) ranks above slug-substring (1)', () => {
    const result = rankPosts(posts, 'rust')
    const titlePrefixIdx = result.findIndex(p => p.slug === 'something')  // title "Rust Reference"
    const slugSubIdx = result.findIndex(p => p.slug === 'my-rust-stuff')  // slug contains "rust"
    expect(titlePrefixIdx).toBeLessThan(slugSubIdx)
  })

  it('returns empty array when no posts match', () => {
    const result = rankPosts(posts, 'zzznomatch')
    expect(result).toHaveLength(0)
  })

  it('matching is case-insensitive', () => {
    const result = rankPosts(posts, 'RUST')
    expect(result.length).toBeGreaterThan(0)
    expect(result.some(p => p.slug === 'rust-syntax')).toBe(true)
  })
})

describe('rankPostsByTag', () => {
  const posts: PostLight[] = [
    note('a', 'Alpha', ['rust', 'lang']),
    note('b', 'Beta',  ['rustacean']),    // tag prefix-match
    note('c', 'Cal',   ['python', 'web']), // no rust
    note('d', 'Delta', []),                 // no tags at all
  ]

  it('returns posts whose tag exactly matches first', () => {
    const r = rankPostsByTag(posts, 'rust')
    // 'a' has exact tag 'rust' → score 2, ranks first
    // 'b' has tag 'rustacean' starts with 'rust' → score 1
    expect(r.map(p => p.slug)).toEqual(['a', 'b'])
  })

  it('excludes posts whose tags do not match', () => {
    const r = rankPostsByTag(posts, 'rust')
    expect(r.some(p => p.slug === 'c')).toBe(false)
    expect(r.some(p => p.slug === 'd')).toBe(false)
  })

  it('returns empty when no tag matches', () => {
    expect(rankPostsByTag(posts, 'xyz')).toEqual([])
  })

  it('is case-insensitive', () => {
    expect(rankPostsByTag(posts, 'RUST').map(p => p.slug)).toEqual(['a', 'b'])
    expect(rankPostsByTag(posts, 'Rust').map(p => p.slug)).toEqual(['a', 'b'])
  })

  it('empty needle returns all tagged posts sorted by tag count', () => {
    const r = rankPostsByTag(posts, '')
    expect(r.map(p => p.slug)).toEqual(['a', 'c', 'b'])  // a has 2 tags, c has 2, b has 1
  })

  it('tolerates a post with undefined tags (defensive)', () => {
    const wonky = [{ slug: 'x', title: 'X', category_slug: 'g', updated_at: 1, tags: undefined as unknown as string[], parent_category: null, parent_slug: null }]
    expect(() => rankPostsByTag(wonky, 'rust')).not.toThrow()
    expect(rankPostsByTag(wonky, 'rust')).toEqual([])
  })
})
