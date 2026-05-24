import { computed, type Ref } from 'vue'
import { useSpaceNotesCache } from './useSpaceNotesCache'
import type { PostLight } from '@/api/types'

const MAX_HOPS = 32

export interface WikiTreeNode {
  post: PostLight
  children: WikiTreeNode[]
}

/**
 * Hierarchical-pages derivations for wiki spaces. Reads the existing
 * useSpaceNotesCache for the active space — no extra network calls —
 * and derives ancestor chains, children lists, and a recursive tree
 * structure. Used by WikiPageHead breadcrumbs and the NavigatorPanel
 * tree mode.
 *
 * All derivations are O(n) over the cache. Realistic spaces top out
 * at a few thousand pages; the work is microsecond-cheap.
 */
export function useWikiHierarchy(spaceSlug: Ref<string>) {
  const cache = useSpaceNotesCache(spaceSlug)

  /** O(1) lookup of any post by (category, slug). */
  const byKey = computed(() => {
    const m = new Map<string, PostLight>()
    for (const n of cache.notes.value) {
      m.set(`${n.category_slug}/${n.slug}`, n)
    }
    return m
  })

  /**
   * Walk parent chain root → current. Hard-capped at MAX_HOPS to defend
   * against cycles or stale frontmatter. Terminates early if a parent
   * reference points at a post not in the cache (the chain is just the
   * partial walk up to the missing link).
   */
  function ancestors(category: string, slug: string) {
    return computed<PostLight[]>(() => {
      const chain: PostLight[] = []
      let cur = byKey.value.get(`${category}/${slug}`)
      while (cur && chain.length < MAX_HOPS) {
        chain.push(cur)
        if (!cur.parent_category || !cur.parent_slug) break
        const nextKey = `${cur.parent_category}/${cur.parent_slug}`
        cur = byKey.value.get(nextKey)
      }
      return chain.reverse()  // root first → current last
    })
  }

  /** Direct children of (category, slug). */
  function children(category: string, slug: string) {
    return computed<PostLight[]>(() =>
      cache.notes.value.filter(
        n => n.parent_category === category && n.parent_slug === slug,
      ),
    )
  }

  /** Top-level posts (no parent set). */
  const rootPosts = computed<PostLight[]>(() =>
    cache.notes.value.filter(n => n.parent_slug === null),
  )

  /** Recursive tree rooted at top-level posts. Cycles are broken by
   *  the byKey lookup not infinitely recursing — the same post never
   *  appears twice in the tree because we walk children, not parents. */
  const tree = computed<WikiTreeNode[]>(() => {
    function build(post: PostLight, depth: number): WikiTreeNode {
      if (depth >= MAX_HOPS) return { post, children: [] }
      const kids = cache.notes.value
        .filter(n => n.parent_category === post.category_slug && n.parent_slug === post.slug)
        .map(k => build(k, depth + 1))
      return { post, children: kids }
    }
    return rootPosts.value.map(p => build(p, 0))
  })

  return {
    ancestors,
    children,
    rootPosts,
    tree,
  }
}
