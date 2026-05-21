import type { PostLight } from '@/api/types'

/**
 * Rank by relevance for autocomplete and navigator search.
 *
 * Scoring (higher wins):
 *   3: slug starts with needle
 *   2: title starts with needle
 *   1: slug or title contains needle
 *   0: no match (excluded from results)
 */
export function scorePost(p: PostLight, needle: string): number {
  const s = p.slug.toLowerCase()
  const t = p.title.toLowerCase()
  if (s.startsWith(needle)) return 3
  if (t.startsWith(needle)) return 2
  if (s.includes(needle) || t.includes(needle)) return 1
  return 0
}

export function rankPosts(posts: PostLight[], query: string): PostLight[] {
  if (!query) return posts
  const needle = query.toLowerCase()
  return posts
    .map(p => ({ p, score: scorePost(p, needle) }))
    .filter(x => x.score > 0)
    .sort((a, b) => b.score - a.score)
    .map(x => x.p)
}

/**
 * Rank by tag match. The needle (without leading `#`) is matched against
 * each post's tags. Scoring:
 *   2: a tag exactly equals the needle
 *   1: a tag starts with the needle (prefix match)
 *   0: no tag matches (post excluded)
 */
export function rankPostsByTag(posts: PostLight[], tagNeedle: string): PostLight[] {
  const needle = tagNeedle.toLowerCase()
  if (!needle) {
    // Empty tag query: surface only posts that HAVE tags, sorted by tag count desc
    return posts
      .filter(p => (p.tags ?? []).length > 0)
      .sort((a, b) => (b.tags?.length ?? 0) - (a.tags?.length ?? 0))
  }
  return posts
    .map(p => {
      const tags = (p.tags ?? []).map(t => t.toLowerCase())
      let score = 0
      for (const t of tags) {
        if (t === needle) { score = Math.max(score, 2); break }
        if (t.startsWith(needle)) score = Math.max(score, 1)
      }
      return { p, score }
    })
    .filter(x => x.score > 0)
    .sort((a, b) => b.score - a.score)
    .map(x => x.p)
}
