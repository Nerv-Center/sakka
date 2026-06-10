import { computed, type Ref } from 'vue'

export interface ForwardLink {
  slug: string
  resolved: boolean
}

const WIKILINK_RE = /\[\[([^\]|]+)(?:\|[^\]]+)?\]\]/g

export function useForwardLinks(
  body: Ref<string>,
  knownSlugs: Ref<Set<string>>,
) {
  const links = computed<ForwardLink[]>(() => {
    const seen = new Set<string>()
    const out: ForwardLink[] = []
    for (const m of body.value.matchAll(WIKILINK_RE)) {
      const rawSlug = m[1]
      if (rawSlug === undefined) continue
      const slug = rawSlug.trim()
      if (!slug || seen.has(slug)) continue
      seen.add(slug)
      out.push({ slug, resolved: knownSlugs.value.has(slug) })
    }
    return out
  })
  return { links }
}
