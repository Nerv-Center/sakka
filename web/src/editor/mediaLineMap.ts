/**
 * Maps media filenames to their source line numbers by scanning the
 * Typst source for #media("filename") calls.
 *
 * Returns a Map of filename → line number (1-based).
 */
export function buildMediaLineMap(source: string): Map<string, number> {
  const map = new Map<string, number>()
  const lines = source.split('\n')
  // Match #media("filename" or media("filename" (inside function calls like #figure)
  const re = /#?media\(\s*"([^"]+)"/g

  for (let i = 0; i < lines.length; i++) {
    let match: RegExpExecArray | null
    re.lastIndex = 0
    while ((match = re.exec(lines[i]!)) !== null) {
      map.set(match[1]!, i + 1) // 1-based line number
    }
  }
  return map
}

/**
 * Injects data-media-line attributes into preview HTML by matching
 * img/video src filenames to the source line map.
 */
export function injectMediaLineAttrs(html: string, lineMap: Map<string, number>): string {
  if (lineMap.size === 0) return html

  // Match <img src="..."> and <video src="...">
  return html.replace(
    /<(img|video)\s([^>]*?)src="([^"]*)"([^>]*?)>/gi,
    (full, tag, before, src, after) => {
      // Extract just the filename from the src URL
      // src could be "/media/photo.jpg" or "https://..." or "__MEDIA_BASE__/photo.jpg"
      const filename = src.split('/').pop() ?? src
      // Also try the full relative path (e.g. "space/photo.jpg")
      const mediaPrefix = '/media/'
      const relPath = src.startsWith(mediaPrefix) ? src.slice(mediaPrefix.length) : filename

      const line = lineMap.get(relPath) ?? lineMap.get(filename)
      if (line != null) {
        return `<${tag} ${before}src="${src}"${after} data-media-line="${line}">`
      }
      return full
    },
  )
}
