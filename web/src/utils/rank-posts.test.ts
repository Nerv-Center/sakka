import { describe, it, expect } from 'vitest'
import { scorePost, rankPosts } from './rank-posts'
import type { PostLight } from '@/api/types'

function note(slug: string, title: string): PostLight {
  return { slug, title, category_slug: 'general', updated_at: 1000 }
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
    expect(result[0].slug).toBe('rust-syntax')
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
