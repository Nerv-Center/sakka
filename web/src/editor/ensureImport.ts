import type { EditorView } from '@codemirror/view'

/** Ensure a symbol is imported from sakka.typ in the editor document.
 *  If an import line exists, appends the symbol. If not, prepends a new line. */
export function ensureSakkaImport(view: EditorView, symbol: string) {
  const doc = view.state.doc.toString()
  const importRe = /^#import\s+"sakka\.typ"\s*:\s*(.+)$/m
  const match = doc.match(importRe)

  if (match) {
    const imports = match[1]!.split(',').map(s => s.trim())
    if (imports.includes(symbol)) return // already imported
    const newLine = match[0] + ', ' + symbol
    const lineStart = doc.indexOf(match[0])
    view.dispatch({
      changes: { from: lineStart, to: lineStart + match[0].length, insert: newLine },
    })
  } else {
    const importLine = `#import "sakka.typ": ${symbol}\n`
    view.dispatch({
      changes: { from: 0, to: 0, insert: importLine },
    })
  }
}
