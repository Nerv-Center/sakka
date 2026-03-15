import { EditorView, showTooltip, type Tooltip } from '@codemirror/view'
import { StateField } from '@codemirror/state'

/** Actions the floating toolbar can trigger. */
export interface FloatingToolbarActions {
  bold: () => void
  italic: () => void
  link: () => void
  heading: (level: number) => void
}

let actions: FloatingToolbarActions | null = null

/** Set the callback actions. Must be called before the extension is active. */
export function setFloatingToolbarActions(a: FloatingToolbarActions) {
  actions = a
}

function createTooltipDOM(): HTMLElement {
  const bar = document.createElement('div')
  bar.className = 'cm-floating-toolbar'

  const buttons: Array<{ label: string; title: string; cls?: string; action: () => void }> = [
    { label: 'B', title: 'Bold', cls: 'bold', action: () => actions?.bold() },
    { label: 'I', title: 'Italic', cls: 'italic', action: () => actions?.italic() },
    { label: '🔗', title: 'Link', action: () => actions?.link() },
    { label: '|', title: '', cls: 'sep', action: () => {} },
    { label: 'H1', title: 'Heading 1', action: () => actions?.heading(1) },
    { label: 'H2', title: 'Heading 2', action: () => actions?.heading(2) },
    { label: 'H3', title: 'Heading 3', action: () => actions?.heading(3) },
  ]

  for (const btn of buttons) {
    if (btn.cls === 'sep') {
      const sep = document.createElement('span')
      sep.className = 'cm-ft-sep'
      bar.appendChild(sep)
      continue
    }
    const el = document.createElement('button')
    el.textContent = btn.label
    el.title = btn.title
    el.className = 'cm-ft-btn'
    if (btn.cls) el.classList.add(`cm-ft-${btn.cls}`)
    el.onmousedown = (e) => {
      e.preventDefault() // keep editor selection
      btn.action()
    }
    bar.appendChild(el)
  }

  return bar
}

const floatingToolbarField = StateField.define<Tooltip | null>({
  create: () => null,
  update(value, tr) {
    const sel = tr.state.selection.main
    // Show only when there's a non-empty selection
    if (sel.empty) return null

    return {
      pos: sel.from,
      above: true,
      strictSide: true,
      arrow: true,
      create: () => ({ dom: createTooltipDOM() }),
    }
  },
  provide: (f) => showTooltip.from(f),
})

/** Theme for the floating toolbar */
const floatingToolbarTheme = EditorView.baseTheme({
  '.cm-tooltip.cm-floating-toolbar': {
    backgroundColor: '#1e1b4b',
    borderRadius: '8px',
    padding: '4px 6px',
    display: 'flex',
    gap: '1px',
    boxShadow: '0 4px 16px rgba(0,0,0,0.35)',
    border: 'none',
  },
  '.cm-tooltip-arrow:before': {
    borderTopColor: '#1e1b4b !important',
  },
  '.cm-tooltip-arrow:after': {
    borderTopColor: '#1e1b4b !important',
  },
  '.cm-ft-btn': {
    color: '#c7d2fe',
    background: 'none',
    border: 'none',
    cursor: 'pointer',
    padding: '4px 8px',
    borderRadius: '4px',
    fontSize: '12px',
    lineHeight: '1',
    fontFamily: 'system-ui, sans-serif',
  },
  '.cm-ft-btn:hover': {
    background: '#312e81',
    color: '#fff',
  },
  '.cm-ft-bold': {
    fontWeight: '700',
  },
  '.cm-ft-italic': {
    fontStyle: 'italic',
  },
  '.cm-ft-sep': {
    width: '1px',
    background: '#4338ca',
    margin: '2px 3px',
    alignSelf: 'stretch',
  },
})

/** CM6 extension that shows a floating toolbar on text selection. */
export function floatingToolbar(): import('@codemirror/state').Extension {
  return [floatingToolbarField, floatingToolbarTheme]
}
