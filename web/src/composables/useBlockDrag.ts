import type { ShallowRef } from 'vue'
import type { EditorView } from '@codemirror/view'
import type { SourceBlock } from '@/editor/blockMap'

/**
 * Block and media line drag-to-reorder handlers.
 *
 * Both functions operate on the CodeMirror document by splitting into lines,
 * removing the source element, adjusting insertion indices, then splicing
 * back together.
 */
export function useBlockDrag(
  editorView: ShallowRef<EditorView | null>,
  previewBlocks: () => SourceBlock[],
) {
  function handleBlockDrag(fromIndex: number, toIndex: number, position: 'before' | 'after') {
    const view = editorView.value
    const blocks = previewBlocks()
    if (!view || !blocks.length) return

    const fromBlock = blocks[fromIndex]
    const toBlock = blocks[toIndex]
    if (!fromBlock || !toBlock || fromIndex === toIndex) return

    const doc = view.state.doc
    const lines = doc.toString().split('\n')

    // Extract the block lines (0-based indices)
    const fromStart = fromBlock.startLine - 1
    const fromEnd = fromBlock.endLine - 1
    const blockLines = lines.slice(fromStart, fromEnd + 1)

    // Include trailing blank line if it exists (visual spacing)
    const lineAfterBlock = lines[fromEnd + 1]
    const hasTrailingBlank = fromEnd + 1 < lines.length && lineAfterBlock !== undefined && lineAfterBlock.trim() === ''

    // Remove the block from the array
    const removeCount = (fromEnd - fromStart + 1) + (hasTrailingBlank ? 1 : 0)
    lines.splice(fromStart, removeCount)

    // Calculate insertion point (adjusted after removal)
    let insertAt: number
    if (position === 'before') {
      insertAt = toBlock.startLine - 1
    } else {
      insertAt = toBlock.endLine // after the last line of the target block
    }

    // Adjust for the removal if it was before the insertion point
    if (fromStart < insertAt) {
      insertAt -= removeCount
    }

    // Ensure blank line separation
    const insertLines = [...blockLines, '']
    lines.splice(insertAt, 0, ...insertLines)

    const newDoc = lines.join('\n')
    view.dispatch({
      changes: { from: 0, to: doc.length, insert: newDoc },
    })
  }

  function handleMediaDrag(fromLine: number, toLine: number, position: 'before' | 'after') {
    const view = editorView.value
    if (!view) return

    const doc = view.state.doc.toString()
    const lines = doc.split('\n')

    const fromIdx = fromLine - 1
    let toIdx = toLine === -1 ? lines.length - 1 : toLine - 1
    if (fromIdx < 0 || fromIdx >= lines.length) return
    if (toIdx < 0 || toIdx >= lines.length) return
    if (fromIdx === toIdx) return

    // Find the block boundary around the target line.
    // If toIdx is inside an indented block (like #figure), find the
    // start/end of that block so we insert outside it.
    if (position === 'before') {
      // Scan backwards to find the block start (line starting at column 0)
      while (toIdx > 0) {
        const line = lines[toIdx]
        if (line === undefined || (!line.match(/^\s/) || line.match(/^\S/))) break
        toIdx--
      }
    } else {
      // Scan forwards to find the block end
      let endIdx = toIdx
      while (endIdx + 1 < lines.length) {
        const nextLine = lines[endIdx + 1]
        if (nextLine === undefined || !nextLine.match(/^\s+\S/)) break
        endIdx++
      }
      toIdx = endIdx
    }

    // Don't move into ourselves
    if (fromIdx === toIdx) return

    // Remove the source line
    const [movedLine] = lines.splice(fromIdx, 1)

    // Calculate new insertion index (adjusted after removal)
    let insertIdx = toIdx
    if (fromIdx < toIdx) insertIdx--
    if (position === 'after') insertIdx++

    lines.splice(insertIdx, 0, movedLine!)

    const newDoc = lines.join('\n')
    view.dispatch({
      changes: { from: 0, to: doc.length, insert: newDoc },
    })
  }

  return { handleBlockDrag, handleMediaDrag }
}
