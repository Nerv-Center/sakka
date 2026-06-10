import { ViewPlugin, type EditorView } from '@codemirror/view'

/**
 * When the user Cmd/Ctrl+clicks on text that's inside a `[[slug]]` (or
 * `[[slug|Display]]`) token in the editor source, fires `onJump(slug)`.
 *
 * Used by notes/wiki mode to navigate between linked notes without
 * leaving the editor. The caller wires `onJump` to a router.push.
 */
export function wikilinkClickPlugin(onJump: (slug: string) => void) {
  return ViewPlugin.fromClass(class {
    private view: EditorView
    constructor(view: EditorView) {
      this.view = view
      this.onClick = this.onClick.bind(this)
      view.dom.addEventListener('click', this.onClick)
    }
    destroy() {
      this.view.dom.removeEventListener('click', this.onClick)
    }
    onClick(e: MouseEvent) {
      const isMod = e.metaKey || e.ctrlKey
      if (!isMod) return
      const pos = this.view.posAtCoords({ x: e.clientX, y: e.clientY })
      if (pos == null) return
      const slug = extractSlugAt(this.view.state.doc.toString(), pos)
      if (slug) {
        e.preventDefault()
        onJump(slug)
      }
    }
  })
}

/**
 * Exported for testing. Returns the slug at the given character position
 * if it's inside a `[[...]]` token on the same line, otherwise null.
 *
 * Supports:
 * - `[[slug]]`           → returns `'slug'`
 * - `[[slug|Display]]`   → returns `'slug'` (before the pipe)
 * - `[[ slug ]]`         → returns `'slug'` (trims whitespace)
 * - Newlines inside `[[` are treated as invalid (no multi-line links)
 */
export function extractSlugAt(source: string, pos: number): string | null {
  // Split into the part before the cursor and after
  const before = source.slice(0, pos)
  const after = source.slice(pos)

  // Restrict search to the current line (don't cross newlines)
  const lineStart = before.lastIndexOf('\n') + 1
  const beforeLine = before.slice(lineStart)

  // Find the last `[[` on this line before or at pos
  const openInLine = beforeLine.lastIndexOf('[[')
  if (openInLine === -1) return null

  // If there's a `]]` between the open bracket and the cursor,
  // the cursor is past a closed link — not inside one
  if (beforeLine.slice(openInLine + 2).includes(']]')) return null

  // Find the closing `]]` on the same line after pos
  const lineEndRel = after.indexOf('\n')
  const lineAfter = lineEndRel === -1 ? after : after.slice(0, lineEndRel)
  const closeRel = lineAfter.indexOf(']]')
  if (closeRel === -1) return null

  // Reconstruct the content between [[ and ]]
  const inside = beforeLine.slice(openInLine + 2) + lineAfter.slice(0, closeRel)
  if (!inside) return null

  // Split on pipe for `[[slug|Display]]` — take the slug part only
  const slug = inside.split('|')[0]!.trim()
  return slug || null
}
