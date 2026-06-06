/**
 * Resolves `__wikilink:slug` placeholder anchors emitted by the Typst
 * compiler into real links against the known-slug map. Mirrors the
 * Rust-side `resolve_wikilinks_in_html` semantics (engine/src/builder.rs):
 *
 *  - If the slug resolves to a known post:
 *      - href is rewritten to `/write/<space>/<category>/<slug>` (the
 *        contributor editor route — any authenticated author can open it;
 *        clicks are intercepted by PreviewPane and routed via vue-router)
 *      - link text is replaced with the target's title IF the current
 *        text equals the raw slug (the [[slug]] form, not [[slug|Custom]])
 *      - class `wikilink-resolved` is added (and `wikilink-broken` removed)
 *  - If the slug does NOT resolve:
 *      - href is set to `#` (no navigation on click)
 *      - class `wikilink-broken` is added (and `wikilink-resolved` removed)
 *      - data-broken-slug attribute holds the original slug for tooling
 *
 * The function is idempotent: running it twice on the same DOM produces
 * the same result — stale classes and data attributes are cleared before
 * new ones are applied.
 */

export interface SlugInfo {
  slug: string
  title: string
  category_slug: string
}

export function resolveWikilinksInDom(
  root: HTMLElement,
  knownSlugs: Map<string, SlugInfo>,
  spaceSlug: string,
): void {
  const anchors = root.querySelectorAll<HTMLAnchorElement>('a[href^="__wikilink:"]')
  for (const a of anchors) {
    const slug = a.getAttribute('href')!.slice('__wikilink:'.length)
    const info = knownSlugs.get(slug)
    if (info) {
      a.setAttribute('href', `/write/${spaceSlug}/${info.category_slug}/${info.slug}`)
      // Title-replacement rule: only when current text equals the raw slug
      // (the [[slug]] form). [[slug|Custom Text]] preserves the custom text.
      if (a.textContent?.trim() === slug) {
        a.textContent = info.title
      }
      a.classList.remove('wikilink-broken')
      a.classList.add('wikilink-resolved')
      a.removeAttribute('data-broken-slug')
    } else {
      a.setAttribute('href', '#')
      a.classList.remove('wikilink-resolved')
      a.classList.add('wikilink-broken')
      a.setAttribute('data-broken-slug', slug)
    }
  }
}
