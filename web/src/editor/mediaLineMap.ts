import { parser } from './typst-parser.js'
import { parseMediaCall } from './mediaParams'

/**
 * Maps media filenames to their source line numbers by scanning the
 * Typst source for #media("filename") calls.
 *
 * Returns a Map of filename → line number (1-based).
 */
export function buildMediaLineMap(source: string): Map<string, number> {
  const map = new Map<string, number>()
  const lines = source.split('\n')
  const duplicates = new Set<string>()
  let line = 0
  let offset = 0
  let parsedLine = -1
  // The whole-document tokenizer excludes multiline comments and raw examples.
  parser.parse(source).iterate({ enter(node) {
    if (node.name !== 'CodeExpr' || source.slice(node.from, node.to) !== '#media') return
    while (offset + lines[line]!.length < node.from) offset += lines[line++]!.length + 1
    if (parsedLine === line) return
    parsedLine = line
    const params = parseMediaCall(lines[line]!)
    if (!params) return
    if (map.has(params.filename)) duplicates.add(params.filename)
    map.set(params.filename, line + 1)
  } })
  // A filename alone cannot identify which repeated image was clicked.
  for (const filename of duplicates) map.delete(filename)
  return map
}

/**
 * Injects data-media-line attributes into preview HTML by matching
 * img/video src filenames to the source line map. `mediaBases` are the
 * address prefixes of the site's own media files.
 */
export function injectMediaLineAttrs(html: string, lineMap: Map<string, number>, mediaBases: string[] = []): string {
  if (lineMap.size === 0) return html

  const mediaTags = /<(img|video)\s([^>]*?)src="([^"]*)"([^>]*?)>/gi
  const prefixes = [...mediaBases, '/media', '__MEDIA_BASE__'].map((base) => `${base}/`)
  const keyFor = (src: string) => src.slice(prefixes.find((prefix) => src.startsWith(prefix))?.length ?? 0)
  const counts = new Map<string, number>()
  for (const match of html.matchAll(mediaTags)) {
    const key = keyFor(match[3]!)
    counts.set(key, (counts.get(key) ?? 0) + 1)
  }

  // Match <img src="..."> and <video src="...">
  return html.replace(
    mediaTags,
    (full, tag, before, src, after) => {
      const key = keyFor(src)
      // Compilation may repeat a call or emit an unsupported call with the same
      // source. Never attach a single source location to multiple rendered images.
      const line = counts.get(key) === 1 ? lineMap.get(key) : undefined
      if (line != null) {
        return `<${tag} ${before}src="${src}"${after} data-media-line="${line}">`
      }
      return full
    },
  )
}
