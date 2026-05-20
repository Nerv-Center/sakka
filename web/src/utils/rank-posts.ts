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
