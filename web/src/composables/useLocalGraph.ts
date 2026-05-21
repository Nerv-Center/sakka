import { computed, type Ref } from 'vue'
import type { BacklinkRef } from '@/api/types'
import type { SlugInfo } from '@/editor/resolveWikilinksFrontend'

export interface GraphNode {
  slug: string
  title: string
  category_slug: string
  /** Whether this node is reachable from a known slug (resolved). Unresolved
   *  forward links are flagged but still rendered (broken state). */
  resolved: boolean
}

export interface GraphData {
  /** The current note — always the center. */
  center: GraphNode
  /** Notes that link TO the current note. */
  incoming: GraphNode[]
  /** Notes the current note links TO (resolved + broken). */
  outgoing: GraphNode[]
  /** Slugs that appear in BOTH incoming and outgoing — mutual links. */
  mutual: Set<string>
}

/**
 * Build the local graph for a note from its backlinks (incoming) and forward
 * link slugs (outgoing). The slug map provides title/category lookup for
 * outgoing nodes; backlinks already carry that data.
 */
export function useLocalGraph(opts: {
  currentSlug: Ref<string>
  currentTitle: Ref<string>
  currentCategory: Ref<string>
  backlinks: Ref<BacklinkRef[]>
  /** Slugs extracted from wikilinks in the body (from useForwardLinks). */
  forwardSlugs: Ref<string[]>
  /** O(1) slug → info map from the notes cache. */
  slugMap: Ref<Map<string, SlugInfo>>
}) {
  const data = computed<GraphData>(() => {
    const incoming: GraphNode[] = opts.backlinks.value.map(b => ({
      slug: b.slug,
      title: b.title,
      category_slug: b.category_slug,
      resolved: true,
    }))

    const outgoing: GraphNode[] = opts.forwardSlugs.value.map(slug => {
      const info = opts.slugMap.value.get(slug)
      return info
        ? { slug, title: info.title, category_slug: info.category_slug, resolved: true }
        : { slug, title: slug, category_slug: '', resolved: false }
    })

    const inSlugs = new Set(incoming.map(n => n.slug))
    const mutual = new Set<string>()
    for (const o of outgoing) {
      if (inSlugs.has(o.slug)) mutual.add(o.slug)
    }

    return {
      center: {
        slug: opts.currentSlug.value,
        title: opts.currentTitle.value,
        category_slug: opts.currentCategory.value,
        resolved: true,
      },
      incoming,
      outgoing,
      mutual,
    }
  })

  return { data }
}
