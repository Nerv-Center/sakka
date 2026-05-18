/**
 * Escape HTML in `snippet`, then wrap occurrences of `[[slug]]` and
 * `[[slug|display-text]]` in <mark> to highlight the wikilink target.
 *
 * The input is HTML-escaped first so raw snippet content (from the DB)
 * cannot inject markup even if it contains `<script>` or similar.
 */
export function highlightWikilink(snippet: string, slug: string): string {
  // 1. Escape HTML to neutralise any markup in the raw snippet
  const escaped = snippet
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')

  // 2. Build a regex that matches [[slug]] and [[slug|anything]]
  const safeSlug = slug.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  const re = new RegExp(`\\[\\[${safeSlug}(?:\\|[^\\]]+)?\\]\\]`, 'g')

  return escaped.replace(re, (match) => {
    // The match came from the already-escaped string, so brackets are the
    // only characters that need attention — they are literal ASCII, not HTML.
    return `<mark>${match}</mark>`
  })
}
