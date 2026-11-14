import { ref, shallowRef, watch, type Ref } from 'vue'
import { Compartment, EditorState, type Extension } from '@codemirror/state'
import { EditorView, keymap, lineNumbers, highlightWhitespace } from '@codemirror/view'
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands'
import { closeBrackets, closeBracketsKeymap, type CompletionSource } from '@codemirror/autocomplete'
import { bracketMatching, foldGutter, foldKeymap, indentUnit } from '@codemirror/language'
import { oneDark } from '@codemirror/theme-one-dark'
import { lintGutter } from '@codemirror/lint'
import { gutterDiffExtension, setBaseline } from '@/editor/gutterDiff'
import { typstLanguage } from '@/editor/typstHighlight'
import { typstAutocomplete, setLibCompletions } from '@/editor/typstAutocomplete'
import { typstLspExtension } from '@/editor/lspClient'
import { wikilinkClickPlugin } from '@/editor/wikilinkClickPlugin'
import { startHoverHighlighter, stopHoverHighlighter } from '@/editor/hoverHighlight'
import { startHoverTabs } from '@/editor/hoverTabs'
import { floatingToolbar, setFloatingToolbarActions } from '@/editor/floatingToolbar'
import { listLibModules } from '@/api/client'
import { createSourceEditorBridge, type SourceEditorBridge } from '@/editor/visual/codemirror-adapter'
import { sourceVimHistory } from '@/editor/visual/source-vim'
import type { EditRejected, SourceSession } from '@/editor/visual/document-types'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { useAdminTheme } from './useAdminTheme'
import { useEditorTheme } from './useEditorTheme'

let vimModule: Promise<typeof import('@replit/codemirror-vim')> | undefined

function loadVim() {
  vimModule ??= import('@replit/codemirror-vim').catch((error: unknown) => {
    vimModule = undefined
    throw error
  })
  return vimModule
}

// Minimal inline light theme derived from admin CSS tokens.
// Keeps the editor visually consistent with the admin palette in light mode.
function buildLightTheme() {
  return EditorView.theme({
    '&': {
      backgroundColor: 'var(--admin-surface)',
      color: 'var(--admin-fg)',
    },
    '.cm-content': {
      caretColor: 'var(--admin-accent)',
    },
    '.cm-cursor, .cm-dropCursor': {
      borderLeftColor: 'var(--admin-accent)',
    },
    '.cm-gutters': {
      backgroundColor: 'var(--admin-bg)',
      color: 'var(--admin-muted)',
      borderRight: '1px solid var(--admin-border)',
    },
    '.cm-activeLineGutter': {
      backgroundColor: 'var(--admin-accent-soft)',
    },
    '.cm-selectionBackground, ::selection': {
      backgroundColor: 'var(--admin-accent-soft)',
    },
  }, { dark: false })
}

function buildAccentOverlay() {
  const accent = getComputedStyle(document.documentElement)
    .getPropertyValue('--admin-accent').trim() || '#1e3d6f'
  return EditorView.theme({
    '.cm-selectionBackground, ::selection': {
      backgroundColor: `${accent}33`,
    },
    '.cm-cursor, .cm-dropCursor': {
      borderLeftColor: accent,
    },
    '.cm-activeLine': {
      backgroundColor: `${accent}0f`,
    },
  })
}

interface UseCodemirrorOptions {
  body: Ref<string>
  /** Captured when initialized. Remount the editor when switching managed documents. */
  sourceSession?: Ref<SourceSession | null>
  onSourceRejected?: (error: EditRejected) => void
  /** Called when doc changes */
  onDocChanged: () => void
  /** Mod-S keymap handler */
  onSave: () => boolean
  /** Called when selection changes. hasSelection is true when from !== to. */
  onSelectionChange?: (hasSelection: boolean, from: number, to: number) => void
  /** Called when selection or doc changes. lineTextUpToCursor is the text on
   *  the current line from line-start to the cursor (i.e. the prefix). */
  onTextChange?: (cursorPos: number, lineTextUpToCursor: string) => void
  /** When non-null, installs a [[ autocomplete source via a reactive Compartment.
   *  Null disables the wikilink autocomplete (blog mode). */
  wikilinkSource?: Ref<CompletionSource | null>
  /** When non-null, installs the Cmd/Ctrl+click jump-to-note plugin.
   *  Null disables it (blog mode). */
  onWikilinkJump?: Ref<((slug: string) => void) | null>
}

export interface LspConfig {
  enabled: boolean
  projectRootUri: string
  space: string
  /** The document's file path under the project root; '' when it has none. */
  documentPath: string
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
  const wordWrap = ref(localStorage.getItem(STORAGE_KEYS.EDITOR_WORDWRAP) === '1')
  const fontSize = ref(parseInt(localStorage.getItem(STORAGE_KEYS.EDITOR_FONTSIZE) ?? '13', 10))
  const lineNumbersOn = ref(localStorage.getItem(STORAGE_KEYS.EDITOR_LINE_NUMBERS) !== '0') // default on
  const tabSize = ref(parseInt(localStorage.getItem(STORAGE_KEYS.EDITOR_TAB_SIZE) ?? '4', 10))
  const showWhitespace = ref(localStorage.getItem(STORAGE_KEYS.EDITOR_SHOW_WHITESPACE) === '1')
  // Accessibility: when true, Tab key escapes the editor instead of
  // inserting an indent — needed for keyboard-only users so they can
  // navigate past the editor with Tab. Default off (editor is a
  // writing surface; Tab indenting is the expected behavior).
  const tabMovesFocus = ref(localStorage.getItem(STORAGE_KEYS.EDITOR_TAB_MOVES_FOCUS) === '1')
  const vimMode = ref(localStorage.getItem(STORAGE_KEYS.EDITOR_VIM_MODE) === '1')
  // Browser-native spell check via the contenteditable spellcheck
  // attribute. Off by default — squiggles are distracting and many
  // writers prefer the editor to leave their text alone.
  const spellCheck = ref(localStorage.getItem(STORAGE_KEYS.EDITOR_SPELL_CHECK) === '1')
  const wrapCompartment = new Compartment()
  const fontSizeCompartment = new Compartment()
  const themeCompartment = new Compartment()
  const accentCompartment = new Compartment()
  const lineNumbersCompartment = new Compartment()
  const tabSizeCompartment = new Compartment()
  const whitespaceCompartment = new Compartment()
  const tabKeymapCompartment = new Compartment()
  const vimCompartment = new Compartment()
  const spellCheckCompartment = new Compartment()
  const wikilinkClickCompartment = new Compartment()

  // Wikilink completion source wrapper. Lives in the typst autocompletion's
  // override list so we don't create a second `autocompletion()` extension —
  // CodeMirror's autocompletion facet refuses to merge two `override` fields
  // ("Config merge conflict for field override"). Reading `wikilinkSource.value`
  // at call time gives us reactivity without a Compartment reconfigure: in blog
  // mode the wrapper returns null and falls through to typst sources.
  const wikilinkSourceWrapper = (ctx: import('@codemirror/autocomplete').CompletionContext) => {
    const src = opts.wikilinkSource?.value
    return src ? src(ctx) : null
  }
  const { seed } = useAdminTheme()
  const { editorMode } = useEditorTheme()

  let stopHoverTabsFn: (() => void) | null = null

  // Pre-fetch lib completions (fire-and-forget)
  listLibModules().then(mods => setLibCompletions(mods)).catch((e) => { console.warn('Failed to load library modules:', e) })

  /**
   * Walk the LSP extension tree and prepend the given completion sources to
   * the autocompletion config's override array. Returns true once a patch is
   * applied. Each source must return null when it doesn't apply so the LSP
   * source still runs for everything else.
   *
   * This is the only safe way to combine custom sources with the LSP's
   * autocompletion in LSP mode — CodeMirror's autocompletion facet refuses
   * to merge two extensions with `override` ("Config merge conflict for
   * field override"), so we mutate the existing override array.
   *
   * Note: an earlier version of this helper wrapped `override[0]` with an
   * async function to inject sakkaParamValueSource. That caused a hover
   * regression (suspected: async wrapping interfered with the LSP's
   * tooltip state). Prepending plain sources to the array — no wrapping,
   * no async around the existing source — sidesteps the issue.
   */
  function prependLspAutocompletionSources(
    ext: unknown,
    sources: CompletionSource[],
  ): boolean {
    if (Array.isArray(ext)) {
      for (const item of ext) {
        if (prependLspAutocompletionSources(item, sources)) return true
      }
      return false
    }
    const cfg = (ext as { value?: { override?: unknown; client?: unknown; documentUri?: unknown } })?.value
    if (
      cfg
      && Array.isArray(cfg.override)
      && typeof (cfg.override as unknown[])[0] === 'function'
      // Ensure this is the autocompletion config, not the LSP client facet
      // (which also has nested objects under `value`).
      && !cfg.client && !cfg.documentUri
    ) {
      (cfg.override as unknown[]).unshift(...sources)
      return true
    }
    return false
  }

  let sourceBridge: SourceEditorBridge | undefined
  let managedSession: SourceSession | null = null
  let stopSourceSync: (() => void) | undefined
  let disposed = false
  async function init(lsp: LspConfig) {
    if (disposed || !editorRef.value || editorView.value) return

    let lspExt: Extension[]
    if (lsp.enabled && lsp.space && lsp.documentPath) {
      const ext = await typstLspExtension(lsp.projectRootUri, lsp.space, lsp.documentPath)
      if (disposed || !editorRef.value) return
      // Inject the wikilink source so `[[...]]` autocomplete works in LSP
      // mode too. The wrapper returns null when wikilink isn't active (blog
      // mode or wrong cursor context), so the LSP source still runs for
      // every other completion.
      prependLspAutocompletionSources(ext, [wikilinkSourceWrapper])
      lspExt = [lintGutter(), ext]
    } else {
      lspExt = [typstAutocomplete([wikilinkSourceWrapper])]
    }

    let vimExtension: Extension = []
    let initialVim: Awaited<ReturnType<typeof loadVim>> | undefined
    if (vimMode.value) {
      try {
        initialVim = await loadVim()
        vimExtension = initialVim.vim()
      } catch (error) {
        console.error('Failed to load Vim mode:', error)
      }
    }
    if (disposed || !editorRef.value || editorView.value) return

    managedSession = opts.sourceSession?.value ?? null
    if (managedSession) {
      sourceBridge = createSourceEditorBridge(managedSession, opts.onSourceRejected)
      opts.body.value = managedSession.snapshot().document.body
      stopSourceSync = managedSession.subscribe(change => {
        if (!managedSession || opts.sourceSession?.value !== managedSession) return
        opts.body.value = managedSession.snapshot().document.body
        if (change.edits.length > 0) opts.onDocChanged()
      })
    }
    const state = EditorState.create({
      doc: sourceBridge?.doc ?? opts.body.value,
      extensions: [
        // Vim mode (when enabled) must come BEFORE the rest of the
        // keymap stack so its modal bindings win over defaultKeymap.
        vimCompartment.of(vimMode.value ? [vimExtension, sourceBridge && initialVim ? sourceVimHistory(sourceBridge, initialVim) : []] : []),
        lineNumbersCompartment.of(lineNumbersOn.value ? lineNumbers() : []),
        tabSizeCompartment.of([
          EditorState.tabSize.of(tabSize.value),
          indentUnit.of(' '.repeat(tabSize.value)),
        ]),
        whitespaceCompartment.of(showWhitespace.value ? highlightWhitespace() : []),
        spellCheckCompartment.of(EditorView.contentAttributes.of({ spellcheck: spellCheck.value ? 'true' : 'false' })),
        foldGutter(),
        sourceBridge ? sourceBridge.extensions : history(),
        keymap.of([
          { key: 'Mod-s', run: () => opts.onSave(), preventDefault: true },
          ...defaultKeymap,
          ...(sourceBridge ? [] : historyKeymap),
          ...foldKeymap,
        ]),
        // Tab keymap as its own compartment so the user's a11y preference
        // (tab moves focus vs tab indents) can be toggled without
        // reconstructing the view.
        tabKeymapCompartment.of(tabMovesFocus.value ? [] : keymap.of([indentWithTab])),
        ...typstLanguage(),
        bracketMatching(),
        closeBrackets(),
        keymap.of(closeBracketsKeymap),
        ...lspExt,
        themeCompartment.of(editorMode.value === 'dark' ? oneDark : buildLightTheme()),
        accentCompartment.of(buildAccentOverlay()),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            if (managedSession) {
              if (opts.sourceSession?.value === managedSession) opts.body.value = managedSession.snapshot().document.body
            } else {
              opts.body.value = update.state.doc.toString()
              opts.onDocChanged()
            }
          }
          if (update.selectionSet || update.docChanged) {
            const sel = update.state.selection.main
            const line = update.state.doc.lineAt(sel.head)
            cursorPos.value = {
              line: line.number,
              col: sel.head - line.from + 1,
              selected: Math.abs(sel.to - sel.from),
            }

            // Optional callbacks for external UI (selection bar, slash command)
            if (update.selectionSet && opts.onSelectionChange) {
              opts.onSelectionChange(sel.from !== sel.to, sel.from, sel.to)
            }
            if (opts.onTextChange) {
              const lineTextUpToCursor = update.state.sliceDoc(line.from, sel.head)
              opts.onTextChange(sel.head, lineTextUpToCursor)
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
        // Wikilink autocomplete is folded into the typst autocompletion's
        // override list above (the wikilinkSourceWrapper). No separate
        // compartment — see comment near wikilinkSourceWrapper declaration.
        // Cmd/Ctrl+click jump — null in blog mode
        wikilinkClickCompartment.of(buildWikilinkClickExt(opts.onWikilinkJump?.value ?? null)),
      ],
    })

    editorView.value = new EditorView({ state, parent: editorRef.value, dispatchTransactions: sourceBridge?.dispatchTransactions })
    sourceBridge?.attach(editorView.value)

    // Start hover tooltip tab restructuring (observes .cm-tooltip mutations)
    if (lsp.enabled) {
      stopHoverTabsFn = startHoverTabs(editorRef.value)
    }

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
  watch(editorMode, (m) => {
    editorView.value?.dispatch({
      effects: themeCompartment.reconfigure(m === 'dark' ? oneDark : buildLightTheme()),
    })
  })

  watch(seed, () => {
    editorView.value?.dispatch({
      effects: accentCompartment.reconfigure(buildAccentOverlay()),
    })
  })

  watch(wordWrap, (wrap) => {
    editorView.value?.dispatch({
      effects: wrapCompartment.reconfigure(wrap ? EditorView.lineWrapping : []),
    })
    localStorage.setItem(STORAGE_KEYS.EDITOR_WORDWRAP, wrap ? '1' : '0')
  })

  watch(fontSize, (size) => {
    editorView.value?.dispatch({
      effects: fontSizeCompartment.reconfigure(EditorView.theme({
        '.cm-content': { fontSize: size + 'px' },
        '.cm-gutters': { fontSize: size + 'px' },
      })),
    })
    localStorage.setItem(STORAGE_KEYS.EDITOR_FONTSIZE, String(size))
  })

  watch(lineNumbersOn, (on) => {
    editorView.value?.dispatch({
      effects: lineNumbersCompartment.reconfigure(on ? lineNumbers() : []),
    })
    localStorage.setItem(STORAGE_KEYS.EDITOR_LINE_NUMBERS, on ? '1' : '0')
  })

  watch(tabSize, (n) => {
    editorView.value?.dispatch({
      effects: tabSizeCompartment.reconfigure([
        EditorState.tabSize.of(n),
        indentUnit.of(' '.repeat(n)),
      ]),
    })
    localStorage.setItem(STORAGE_KEYS.EDITOR_TAB_SIZE, String(n))
  })

  watch(showWhitespace, (on) => {
    editorView.value?.dispatch({
      effects: whitespaceCompartment.reconfigure(on ? highlightWhitespace() : []),
    })
    localStorage.setItem(STORAGE_KEYS.EDITOR_SHOW_WHITESPACE, on ? '1' : '0')
  })

  watch(tabMovesFocus, (on) => {
    editorView.value?.dispatch({
      effects: tabKeymapCompartment.reconfigure(on ? [] : keymap.of([indentWithTab])),
    })
    localStorage.setItem(STORAGE_KEYS.EDITOR_TAB_MOVES_FOCUS, on ? '1' : '0')
  })

  let vimRequest = 0
  watch(vimMode, async (on) => {
    const request = ++vimRequest
    localStorage.setItem(STORAGE_KEYS.EDITOR_VIM_MODE, on ? '1' : '0')
    const view = editorView.value
    if (disposed || !view) return
    if (!on) {
      view.dispatch({ effects: vimCompartment.reconfigure([]) })
      return
    }
    try {
      const api = await loadVim()
      if (disposed || request !== vimRequest || !vimMode.value || editorView.value !== view) return
      view.dispatch({ effects: vimCompartment.reconfigure([api.vim(), sourceBridge ? sourceVimHistory(sourceBridge, api) : []]) })
    } catch (error) {
      console.error('Failed to load Vim mode:', error)
    }
  })

  watch(spellCheck, (on) => {
    editorView.value?.dispatch({
      effects: spellCheckCompartment.reconfigure(
        EditorView.contentAttributes.of({ spellcheck: on ? 'true' : 'false' }),
      ),
    })
    localStorage.setItem(STORAGE_KEYS.EDITOR_SPELL_CHECK, on ? '1' : '0')
  })

  // --- Wikilink helpers ---

  function buildWikilinkClickExt(handler: ((slug: string) => void) | null) {
    if (!handler) return []
    return wikilinkClickPlugin(handler)
  }
  // Note: wikilinkSource is read lazily through wikilinkSourceWrapper above,
  // so no reactive Compartment reconfigure is needed when the ref flips.

  if (opts.onWikilinkJump) {
    watch(opts.onWikilinkJump, (handler) => {
      editorView.value?.dispatch({
        effects: wikilinkClickCompartment.reconfigure(buildWikilinkClickExt(handler)),
      })
    })
  }

  function resetBaseline(savedBody?: string) {
    if (!editorView.value) return
    editorView.value.dispatch({
      effects: setBaseline.of(savedBody ?? editorView.value.state.doc.toString()),
    })
  }

  /** Replace the editor's document content. Used when switching to a different
   *  post within the same EditorPage mount (route change without re-mount). */
  function setBody(content: string) {
    const view = editorView.value
    if (!view) return
    if (managedSession) {
      const snapshot = managedSession.snapshot()
      if (content !== snapshot.document.body) {
        opts.onSourceRejected?.({ kind: 'rejected', revision: snapshot.revision, code: 'unsupported_edit' })
      } else sourceBridge?.attach(view)
      return
    }
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: content },
    })
  }

  function destroy() {
    disposed = true
    stopSourceSync?.()
    stopSourceSync = undefined
    sourceBridge?.destroy()
    sourceBridge = undefined
    stopHoverHighlighter()
    stopHoverTabsFn?.()
    stopHoverTabsFn = null
    editorView.value?.destroy()
    editorView.value = null
  }

  return {
    editorRef, editorView, cursorPos,
    wordWrap, fontSize, lineNumbersOn, tabSize, showWhitespace, tabMovesFocus, vimMode, spellCheck,
    init, resetBaseline, setBody, destroy,
    settled: () => sourceBridge?.settled() ?? Promise.resolve(),
    composing: () => sourceBridge?.composing ?? editorView.value?.composing ?? false,
  }
}
