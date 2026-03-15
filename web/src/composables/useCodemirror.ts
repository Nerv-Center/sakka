import { ref, shallowRef, type Ref } from 'vue'
import { EditorState } from '@codemirror/state'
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

export function useCodemirror(opts: UseCodemirrorOptions) {
  const editorRef = ref<HTMLElement | null>(null)
  const editorView = shallowRef<EditorView | null>(null)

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
        }),
        gutterDiffExtension(),
        EditorView.theme({
          '&': { height: '100%' },
          '.cm-scroller': { overflow: 'auto' },
        }),
      ],
    })

    editorView.value = new EditorView({ state, parent: editorRef.value })
    startHoverHighlighter()
  }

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

  return { editorRef, editorView, init, resetBaseline, destroy }
}
