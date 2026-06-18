import { ref, shallowRef, watch } from 'vue'
import { Compartment, EditorState } from '@codemirror/state'
import { EditorView, keymap, lineNumbers } from '@codemirror/view'
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands'
import { closeBrackets, closeBracketsKeymap } from '@codemirror/autocomplete'
import { bracketMatching, indentUnit } from '@codemirror/language'
import { css as cssLang } from '@codemirror/lang-css'
import { oneDark } from '@codemirror/theme-one-dark'
import { useEditorTheme } from './useEditorTheme'

// A focused CSS CodeMirror — syntax highlighting + line numbers + bracket
// matching, nothing else. Deliberately separate from useCodemirror (which
// carries Typst language, LSP, wikilinks, gutter-diff, floating toolbar — all
// irrelevant to a small scoped-CSS surface). Reuses the project's installed
// @codemirror/* packages; adds no new dependency.

// Inline light theme derived from admin tokens, matching useCodemirror so the
// CSS editor looks consistent with the post editor in light mode.
function buildLightTheme() {
  return EditorView.theme({
    '&': {
      backgroundColor: 'var(--admin-surface)',
      color: 'var(--admin-fg)',
    },
    '.cm-content': { caretColor: 'var(--admin-accent)' },
    '.cm-cursor, .cm-dropCursor': { borderLeftColor: 'var(--admin-accent)' },
    '.cm-gutters': {
      backgroundColor: 'var(--admin-bg)',
      color: 'var(--admin-muted)',
      borderRight: '1px solid var(--admin-border)',
    },
    '.cm-activeLineGutter': { backgroundColor: 'var(--admin-accent-soft)' },
    '.cm-selectionBackground, ::selection': { backgroundColor: 'var(--admin-accent-soft)' },
  }, { dark: false })
}

interface UseCardCssEditorOptions {
  /** Initial document content. */
  initial: string
  /** Called with the new content on every document edit. */
  onChange: (value: string) => void
  /** Mod-S handler — return true to mark the key handled. */
  onSave: () => boolean
}

export function useCardCssEditor(opts: UseCardCssEditorOptions) {
  const editorRef = ref<HTMLElement | null>(null)
  const editorView = shallowRef<EditorView | null>(null)
  const themeCompartment = new Compartment()
  const { editorMode } = useEditorTheme()

  function mount() {
    if (!editorRef.value || editorView.value) return
    const state = EditorState.create({
      doc: opts.initial,
      extensions: [
        lineNumbers(),
        history(),
        keymap.of([
          { key: 'Mod-s', run: () => opts.onSave(), preventDefault: true },
          indentWithTab,
          ...defaultKeymap,
          ...historyKeymap,
          ...closeBracketsKeymap,
        ]),
        EditorState.tabSize.of(2),
        indentUnit.of('  '),
        cssLang(),
        bracketMatching(),
        closeBrackets(),
        themeCompartment.of(editorMode.value === 'dark' ? oneDark : buildLightTheme()),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            opts.onChange(update.state.doc.toString())
          }
        }),
        EditorView.theme({
          '&': { height: '100%' },
          '.cm-scroller': { overflow: 'auto', fontFamily: 'var(--admin-mono, ui-monospace, monospace)' },
        }),
      ],
    })
    editorView.value = new EditorView({ state, parent: editorRef.value })
  }

  // Keep the editor theme in step with the admin light/dark mode.
  watch(editorMode, (m) => {
    editorView.value?.dispatch({
      effects: themeCompartment.reconfigure(m === 'dark' ? oneDark : buildLightTheme()),
    })
  })

  /** Replace the document, but only when it actually differs — so an external
   *  push (e.g. the hidden e2e mirror, or a Reset) updates the editor without
   *  fighting the user's own typing or moving their cursor on every keystroke. */
  function setContent(content: string) {
    const view = editorView.value
    if (!view) return
    if (view.state.doc.toString() === content) return
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: content },
    })
  }

  function destroy() {
    editorView.value?.destroy()
    editorView.value = null
  }

  return { editorRef, editorView, mount, setContent, destroy }
}
