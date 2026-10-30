import { Prec, type Extension } from '@codemirror/state'
import { EditorView, ViewPlugin } from '@codemirror/view'
import type { SourceEditorBridge } from './codemirror-adapter'

type VimApi = Pick<typeof import('@replit/codemirror-vim'), 'getCM' | 'Vim'>
type SharedHistory = Pick<SourceEditorBridge, 'undo' | 'redo' | 'composing'>

/** Local keyboard/dialog interception; never changes Vim's global commands or mappings. */
export function sourceVimHistory(history: SharedHistory, api: VimApi): Extension {
  function normal(event: KeyboardEvent, view: EditorView): boolean {
    const cm = api.getCM(view), state = cm?.state.vim
    if (!cm || !state || state.insertMode || state.visualMode || state.exMode || state.inputState.operator) return false
    const digits = state.inputState.keyBuffer.join('')
    if (digits !== '' && !/^[1-9][0-9]*$/.test(digits)) return false
    const undo = event.key === 'u' && !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey
    const redo = event.key.toLowerCase() === 'r' && event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey
    if (!undo && !redo) return false
    if (history.composing) { event.preventDefault(); event.stopPropagation(); return true }
    const count = Number.parseInt(digits, 10) || state.inputState.getRepeat() || 1
    // Let Vim clear its own count/operator state through its public Escape API.
    api.Vim.handleKey(cm, '<Esc>', 'user')
    run(cm, undo, count)
    event.preventDefault()
    event.stopPropagation()
    return true
  }
  function run(cm: NonNullable<ReturnType<VimApi['getCM']>>, undo: boolean, count: number): void {
    for (let i = 0; i < count; i++) if (!(undo ? history.undo() : history.redo())) break
    // A shared undo may restore a selected source range. Vim normal-mode undo
    // returns to a block cursor, rather than entering visual mode on that range.
    if (cm.state.vim?.visualMode) api.Vim.exitVisualMode(cm as import('@replit/codemirror-vim').CodeMirrorV)
  }
  return [
    Prec.highest(EditorView.domEventHandlers({ keydown: normal })),
    ViewPlugin.define(view => {
      function ex(event: KeyboardEvent): void {
        if (event.key !== 'Enter') return
        const cm = api.getCM(view), input = event.target
        const dialog = cm?.state.dialog
        if (!cm || !(input instanceof HTMLInputElement) || !dialog?.contains(input)
          || !dialog.textContent?.trimStart().startsWith(':')) return
        const command = input.value.trim().replace(/^:/, '')
        const undo = /^(?:u|un|und|undo)$/.test(command), redo = /^(?:red|redo)$/.test(command)
        if (!undo && !redo) return
        event.preventDefault()
        event.stopImmediatePropagation()
        if (history.composing) return
        run(cm, undo, 1)
        // Vim owns prompt closure, command history and input-state cleanup.
        // Its normal Escape path records this command and closes the real dialog.
        const cancel = new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true, cancelable: true })
        input.dispatchEvent(cancel)
      }
      // Ex prompts are outside contentDOM, so use capture on this editor only.
      view.dom.addEventListener('keydown', ex, true)
      return { destroy: () => view.dom.removeEventListener('keydown', ex, true) }
    }),
  ]
}
