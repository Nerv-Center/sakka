/**
 * The keys the writing view holds while it waits for a parse, and how a held key runs again. A replayed keydown
 * is synthetic, so the browser moves no caret and deletes nothing for it; when none of the view's handlers takes
 * the key, its browser action is applied here: arrows, Home, End, Page Up and Page Down move or extend the
 * selection, and Backspace and Delete delete the selection or the character or word beside the caret. Other
 * keys, such as Escape, Mod+S or Mod+C, are not held: the page and the browser keep them.
 */
import { isiOS, isMacOS } from '@tiptap/core'
import { Selection, TextSelection } from '@tiptap/pm/state'
import type { EditorView } from '@tiptap/pm/view'
import { modKey } from './shortcut-keys'
import type { HeldStep, KeyStroke } from './held-input'

const MOVES = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'PageUp', 'PageDown'])
const EDITS = new Set(['Enter', 'Backspace', 'Delete'])
// Select all, bold, italic and code.
const SHORTCUTS = new Set(['a', 'b', 'i', 'e'])

/**
 * Whether the view holds `event` while it waits, and whether running it again edits the document;
 * undefined for a key the view leaves to the page and the browser. Tab is held only in a table.
 * `history` marks Undo and Redo, with Ctrl or Cmd as the view takes them: they change the source, not the
 * view, so they wait only for held input sent before them.
 */
export function heldKey(event: KeyboardEvent, inTable: () => boolean): { edits: boolean; history?: true } | undefined {
  if (MOVES.has(event.key)) return { edits: false }
  if (EDITS.has(event.key)) return { edits: true }
  if (event.key === 'Tab') return inTable() ? { edits: true } : undefined
  const name = event.key.toLowerCase()
  if ((event.ctrlKey || event.metaKey) && (name === 'z' || name === 'y')) return { edits: true, history: true }
  if (modKey(event) && !event.altKey && SHORTCUTS.has(name)) return { edits: name !== 'a' }
  return undefined
}

/** A keydown of `key` with no modifier but Shift, for input that arrives without one. */
export const plainStroke = (key: string, shiftKey = false): KeyStroke => ({ key, code: key, shiftKey, ctrlKey: false, altKey: false, metaKey: false })

/**
 * The step a `beforeinput` stands for when it arrives while input is held: text, or the key a phone keyboard or
 * dictation sends as an input event. Undefined for input the view takes another way: composition text, a paste
 * and a cut; `'refused'` for any other.
 */
export function inputEventStep(event: InputEvent, undo: () => boolean, redo: () => boolean): HeldStep | 'refused' | undefined {
  const key = (name: string, shiftKey = false): HeldStep => ({ kind: 'key', stroke: plainStroke(name, shiftKey), edits: true })
  switch (event.inputType) {
    case 'insertText': return event.data ? { kind: 'text', text: event.data } : undefined
    case 'insertParagraph': return key('Enter')
    case 'insertLineBreak': return key('Enter', true)
    case 'deleteContentBackward': return key('Backspace')
    case 'deleteContentForward': return key('Delete')
    case 'historyUndo': return { kind: 'call', run: undo }
    case 'historyRedo': return { kind: 'call', run: redo }
    case 'insertCompositionText': case 'insertFromPaste': case 'deleteByCut': return undefined
    default: return 'refused'
  }
}

export function strokeOf(event: KeyboardEvent): KeyStroke {
  return { key: event.key, code: event.code, shiftKey: event.shiftKey, ctrlKey: event.ctrlKey, altKey: event.altKey, metaKey: event.metaKey }
}

/** Sends `stroke` to the view as a keydown, then applies the browser's action when no handler took it. */
export function replayKey(view: EditorView, stroke: KeyStroke): void {
  const event = new KeyboardEvent('keydown', { ...stroke, bubbles: false, cancelable: true })
  view.dom.dispatchEvent(event)
  if (!event.defaultPrevented && !view.isDestroyed) browserAction(view, stroke)
}

type Granularity = 'character' | 'word' | 'line' | 'lineboundary'
function browserAction(view: EditorView, stroke: KeyStroke): void {
  const apple = isMacOS() || isiOS(), extend = stroke.shiftKey
  const across: Granularity = apple && stroke.metaKey ? 'lineboundary' : (apple ? stroke.altKey : stroke.ctrlKey) ? 'word' : 'character'
  switch (stroke.key) {
    case 'Backspace': case 'Delete': {
      if (view.state.selection.empty && !move(view, true, stroke.key === 'Delete' ? 'forward' : 'backward', across)) return
      if (!view.state.selection.empty) view.dispatch(view.state.tr.deleteSelection().scrollIntoView())
      return
    }
    case 'ArrowLeft': case 'ArrowRight': move(view, extend, stroke.key === 'ArrowLeft' ? 'left' : 'right', across); return
    case 'ArrowUp': case 'ArrowDown': {
      const backward = stroke.key === 'ArrowUp'
      if (apple && stroke.metaKey) toEdge(view, extend, backward)
      else move(view, extend, backward ? 'backward' : 'forward', 'line')
      return
    }
    case 'Home': case 'End': {
      // On Apple systems Home and End scroll the page and leave the caret where it is.
      if (apple) return
      if (stroke.ctrlKey) toEdge(view, extend, stroke.key === 'Home')
      else move(view, extend, stroke.key === 'Home' ? 'backward' : 'forward', 'lineboundary')
      return
    }
    case 'PageUp': case 'PageDown': page(view, extend, stroke.key === 'PageUp')
  }
}

/**
 * Moves or extends the selection as the browser does for the key, through `Selection.modify` from the editor's
 * selection while the view has the focus; otherwise, or for a selection that is not text, by ProseMirror positions,
 * where left is backward. False when the selection could not move.
 */
function move(view: EditorView, extend: boolean, direction: 'backward' | 'forward' | 'left' | 'right', granularity: Granularity): boolean {
  const state = view.state, selected = state.selection, dom = view.dom.ownerDocument.getSelection()
  if (dom && typeof dom.modify === 'function' && view.hasFocus() && selected instanceof TextSelection) {
    const anchor = view.domAtPos(selected.anchor), head = view.domAtPos(selected.head)
    dom.setBaseAndExtent(anchor.node, anchor.offset, head.node, head.offset)
    dom.modify(extend ? 'extend' : 'move', direction, granularity)
    if (dom.anchorNode && dom.focusNode && view.dom.contains(dom.anchorNode) && view.dom.contains(dom.focusNode)) {
      const next = TextSelection.between(state.doc.resolve(view.posAtDOM(dom.anchorNode, dom.anchorOffset)), state.doc.resolve(view.posAtDOM(dom.focusNode, dom.focusOffset)))
      if (next.eq(selected)) return false
      view.dispatch(state.tr.setSelection(next).scrollIntoView())
      return true
    }
  }
  const $head = selected.$head, backward = direction === 'backward' || direction === 'left'
  let target: Selection | undefined | null
  if (granularity === 'lineboundary' && $head.parent.inlineContent) target = TextSelection.create(state.doc, backward ? $head.start() : $head.end())
  else if (granularity === 'line' && $head.depth > 0) target = Selection.findFrom(state.doc.resolve(backward ? $head.before() : $head.after()), backward ? -1 : 1, true)
  else {
    const at = $head.pos + (backward ? -1 : 1)
    if (at < 0 || at > state.doc.content.size) return false
    const $at = state.doc.resolve(at)
    target = $at.parent.inlineContent ? TextSelection.create(state.doc, at) : Selection.findFrom($at, backward ? -1 : 1, true)
  }
  if (!target) return false
  const next = extend ? TextSelection.between(selected.$anchor, target.$head) : target
  if (next.eq(selected)) return false
  view.dispatch(state.tr.setSelection(next).scrollIntoView())
  return true
}

function toEdge(view: EditorView, extend: boolean, start: boolean): void {
  const state = view.state, target = start ? Selection.atStart(state.doc) : Selection.atEnd(state.doc)
  view.dispatch(state.tr.setSelection(extend ? TextSelection.between(state.selection.$anchor, target.$head) : target).scrollIntoView())
}

/** Moves the caret by the window's height, or to the start or end of the body when no position lies there. */
function page(view: EditorView, extend: boolean, up: boolean): void {
  const state = view.state, window = view.dom.ownerDocument.defaultView
  let found: number | undefined
  try {
    const at = view.coordsAtPos(state.selection.head), height = window?.innerHeight ?? 0
    found = view.posAtCoords({ left: at.left, top: up ? at.top - height : at.bottom + height })?.pos
  } catch { found = undefined }
  if (found === undefined) { toEdge(view, extend, up); return }
  const target = Selection.near(state.doc.resolve(found))
  view.dispatch(state.tr.setSelection(extend ? TextSelection.between(state.selection.$anchor, target.$head) : target).scrollIntoView())
}
