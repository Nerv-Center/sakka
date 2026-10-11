import type { Ref } from 'vue'
import type { EditorView } from '@codemirror/view'
import type { SourceBlock } from '@/editor/blockMap'
import type EditorTab from '@/components/editor/EditorTab.vue'
import { ensureSakkaImport } from '@/editor/ensureImport'
import { TYPST_INSERTIONS } from '@/editor/typstInsertions'

/** Applies toolbar insertions and preview drag operations to the document. */
export function useEditorCommands(
  editorView: Ref<EditorView | null>,
  previewBlocks: Ref<SourceBlock[]>,
  body: Ref<string>,
  editorTabRef: Ref<InstanceType<typeof EditorTab> | null>,
) {
  function handleBlockDrag(fromIndex: number, toIndex: number, position: 'before' | 'after') {
    const view = editorView.value
    const blocks = previewBlocks.value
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
    const hasTrailingBlank = fromEnd + 1 < lines.length && lines[fromEnd + 1]!.trim() === ''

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
      while (toIdx > 0 && lines[toIdx]!.match(/^\s/) && !lines[toIdx]!.match(/^\S/)) {
        toIdx--
      }
    } else {
      // Scan forwards to find the block end
      let endIdx = toIdx
      while (endIdx + 1 < lines.length && lines[endIdx + 1]!.match(/^\s+\S/)) {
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



  // --- Import .typ file ---
  function handleImportFile(content: string) {
    body.value = content
    const view = editorView.value
    if (view) {
      view.dispatch({
        changes: { from: 0, to: view.state.doc.length, insert: content },
      })
    }
  }

  // --- TypstToolbar + SelectionFormatBar + SlashCommandPopover handlers ---

  /** Maps insertion IDs to their sakka.typ import symbol. */
  const SAKKA_IMPORT_MAP: Record<string, string> = {
    media: 'media',
    youtube: 'youtube',
    accordion: 'accordion',
    callout: 'callout',
    carousel: 'carousel',
    compare: 'compare',
    sorttable: 'sort-table',
  }

  /**
   * Insert a snippet by id, honouring wrapper/prefix/snippet styles.
   * Also strips a leading /word slash-command prefix if the cursor is
   * immediately after one (safe to call from both toolbar clicks and
   * slash command picks).
   */
  function handleInsertSnippet(id: string) {
    const view = editorView.value
    if (!view) return
    const item = TYPST_INSERTIONS.find(x => x.id === id)
    if (!item) return

    // Remove slash-command prefix if present at cursor
    const cursorHead = view.state.selection.main.head
    const cursorLine = view.state.doc.lineAt(cursorHead)
    const lineUpToCursor = view.state.sliceDoc(cursorLine.from, cursorHead)
    const slashMatch = lineUpToCursor.match(/\/\w*$/)
    if (slashMatch && slashMatch.index !== undefined) {
      const slashStart = cursorLine.from + slashMatch.index
      view.dispatch({ changes: { from: slashStart, to: cursorHead, insert: '' } })
      editorTabRef.value?.hideSlash()
    }

    // Re-read selection after possible slash deletion
    const sel = view.state.selection.main
    const selectionText = view.state.sliceDoc(sel.from, sel.to)
    let snippet: string
    let insertFrom = sel.from
    let insertTo = sel.to
    let cursorAfter: number | undefined

    if (item.wrapper) {
      snippet = `${item.wrapper}${selectionText}${item.wrapper}`
      cursorAfter = sel.from + item.wrapper.length + selectionText.length
    } else if (item.prefix) {
      const line = view.state.doc.lineAt(sel.from)
      insertFrom = line.from
      insertTo = line.from
      snippet = item.prefix
      cursorAfter = line.from + item.prefix.length
    } else if (item.snippet) {
      const placeholderIdx = item.snippet.indexOf('$0')
      snippet = item.snippet.replace('$0', '')
      cursorAfter = placeholderIdx >= 0 ? sel.from + placeholderIdx : sel.from + snippet.length
      insertTo = sel.from
    } else {
      return
    }

    // Auto-import sakka.typ symbols where needed
    if (SAKKA_IMPORT_MAP[id]) ensureSakkaImport(view, SAKKA_IMPORT_MAP[id])

    view.dispatch({
      changes: { from: insertFrom, to: insertTo, insert: snippet },
      selection: cursorAfter != null ? { anchor: cursorAfter } : undefined,
    })
    view.focus()
  }

  /** Selection format bar uses the same wrap/snippet machinery. */
  function handleSelectionFormat(id: string) {
    handleInsertSnippet(id)
  }

  return { handleBlockDrag, handleMediaDrag, handleImportFile, handleInsertSnippet, handleSelectionFormat }
}
