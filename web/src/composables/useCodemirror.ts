import { ref, shallowRef, watch, type Ref } from 'vue'
import { Compartment, EditorState } from '@codemirror/state'
import { EditorView, keymap, lineNumbers } from '@codemirror/view'
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands'
import { closeBrackets, closeBracketsKeymap } from '@codemirror/autocomplete'
import { bracketMatching } from '@codemirror/language'
import { oneDark } from '@codemirror/theme-one-dark'
import { lintGutter } from '@codemirror/lint'
import { gutterDiffExtension, setBaseline } from '@/editor/gutterDiff'
import { typstLanguage } from '@/editor/typstHighlight'
import { typstAutocomplete, setLibCompletions } from '@/editor/typstAutocomplete'
import { typstLspExtension } from '@/editor/lspClient'
import { startHoverHighlighter, stopHoverHighlighter } from '@/editor/hoverHighlight'
import { floatingToolbar, setFloatingToolbarActions } from '@/editor/floatingToolbar'
import { listLibModules } from '@/api/client'

interface UseCodemirrorOptions {
  body: Ref<string>
  /** Called when doc changes */
  onDocChanged: () => void
  /** Mod-S keymap handler */
  onSave: () => boolean
}

interface LspConfig {
  enabled: boolean
  projectRootUri: string
  space: string
  category: string
  slug: string
}

export interface CursorPosition {
  line: number
  col: number
  /** Length of selection, 0 if no selection */
  selected: number
}

export function useCodemirror(opts: UseCodemirrorOptions) {
  const editorRef = ref<HTMLElement | null>(null)
  const editorView = shallowRef<EditorView | null>(null)
  const cursorPos = ref<CursorPosition>({ line: 1, col: 1, selected: 0 })

  // Dynamic settings via CM6 compartments
  const wordWrap = ref(localStorage.getItem('sakka-editor-wordwrap') === '1')
  const fontSize = ref(parseInt(localStorage.getItem('sakka-editor-fontsize') ?? '13', 10))
  const wrapCompartment = new Compartment()
  const fontSizeCompartment = new Compartment()

  // Pre-fetch lib completions (fire-and-forget)
  listLibModules().then(mods => setLibCompletions(mods)).catch(() => {})

  async function init(lsp: LspConfig) {
    if (!editorRef.value || editorView.value) return

    const lspExt = lsp.enabled && lsp.space && lsp.category && lsp.slug
      ? [lintGutter(), await typstLspExtension(lsp.projectRootUri, lsp.space, lsp.category, lsp.slug)]
      : [typstAutocomplete()]

    const state = EditorState.create({
      doc: opts.body.value,
      extensions: [
        lineNumbers(),
        history(),
        keymap.of([
          { key: 'Mod-s', run: () => opts.onSave(), preventDefault: true },
          ...defaultKeymap,
          ...historyKeymap,
        ]),
        ...typstLanguage(),
        bracketMatching(),
        closeBrackets(),
        keymap.of(closeBracketsKeymap),
        ...lspExt,
        oneDark,
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            opts.body.value = update.state.doc.toString()
            opts.onDocChanged()
          }
          if (update.selectionSet || update.docChanged) {
            const sel = update.state.selection.main
            const line = update.state.doc.lineAt(sel.head)
            cursorPos.value = {
              line: line.number,
              col: sel.head - line.from + 1,
              selected: Math.abs(sel.to - sel.from),
            }
          }
        }),
        gutterDiffExtension(),
        floatingToolbar(),
        wrapCompartment.of(wordWrap.value ? EditorView.lineWrapping : []),
        fontSizeCompartment.of(EditorView.theme({
          '.cm-content': { fontSize: fontSize.value + 'px' },
          '.cm-gutters': { fontSize: fontSize.value + 'px' },
        })),
        EditorView.theme({
          '&': { height: '100%' },
          '.cm-scroller': { overflow: 'auto' },
        }),
      ],
    })

    editorView.value = new EditorView({ state, parent: editorRef.value })

    // Wire floating toolbar actions
    setFloatingToolbarActions({
      bold() {
        const v = editorView.value
        if (!v) return
        const { from, to } = v.state.selection.main
        const sel = v.state.sliceDoc(from, to)
        v.dispatch({
          changes: { from, to, insert: `*${sel}*` },
          selection: { anchor: from + 1, head: from + 1 + sel.length },
        })
        v.focus()
      },
      italic() {
        const v = editorView.value
        if (!v) return
        const { from, to } = v.state.selection.main
        const sel = v.state.sliceDoc(from, to)
        v.dispatch({
          changes: { from, to, insert: `_${sel}_` },
          selection: { anchor: from + 1, head: from + 1 + sel.length },
        })
        v.focus()
      },
      link() {
        const v = editorView.value
        if (!v) return
        const { from, to } = v.state.selection.main
        const sel = v.state.sliceDoc(from, to)
        const snippet = `#link("url")[${sel}]`
        v.dispatch({
          changes: { from, to, insert: snippet },
          selection: { anchor: from + 7, head: from + 10 },
        })
        v.focus()
      },
      heading(level: number) {
        const v = editorView.value
        if (!v) return
        const { head } = v.state.selection.main
        const line = v.state.doc.lineAt(head)
        const prefix = '='.repeat(level) + ' '
        // Remove existing heading prefix if any
        const existing = line.text.match(/^(=+)\s/)
        if (existing) {
          v.dispatch({
            changes: { from: line.from, to: line.from + existing[0].length, insert: prefix },
          })
        } else {
          v.dispatch({
            changes: { from: line.from, insert: prefix },
          })
        }
        v.focus()
      },
    })

    startHoverHighlighter()
  }

  // Reconfigure compartments when settings change
  watch(wordWrap, (wrap) => {
    editorView.value?.dispatch({
      effects: wrapCompartment.reconfigure(wrap ? EditorView.lineWrapping : []),
    })
    localStorage.setItem('sakka-editor-wordwrap', wrap ? '1' : '0')
  })

  watch(fontSize, (size) => {
    editorView.value?.dispatch({
      effects: fontSizeCompartment.reconfigure(EditorView.theme({
        '.cm-content': { fontSize: size + 'px' },
        '.cm-gutters': { fontSize: size + 'px' },
      })),
    })
    localStorage.setItem('sakka-editor-fontsize', String(size))
  })

  function resetBaseline() {
    if (!editorView.value) return
    editorView.value.dispatch({
      effects: setBaseline.of(editorView.value.state.doc.toString()),
    })
  }

  function destroy() {
    stopHoverHighlighter()
    editorView.value?.destroy()
    editorView.value = null
  }

  return { editorRef, editorView, cursorPos, wordWrap, fontSize, init, resetBaseline, destroy }
}
