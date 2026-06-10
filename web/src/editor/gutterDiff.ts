import { EditorView, gutter, GutterMarker } from '@codemirror/view'
import { StateField, StateEffect } from '@codemirror/state'

/** Dispatch this effect to update the baseline (last-committed content). */
export const setBaseline = StateEffect.define<string>()

// --- Gutter markers ---

class ChangeMarker extends GutterMarker {
  constructor(readonly className: string) { super() }
  toDOM() {
    const el = document.createElement('div')
    el.className = this.className
    return el
  }
  eq(other: GutterMarker) {
    return other instanceof ChangeMarker && other.className === this.className
  }
}

const addedMarker = new ChangeMarker('cm-diff-added')
const modifiedMarker = new ChangeMarker('cm-diff-modified')

// --- State ---

interface DiffState {
  baseline: string[]
  changes: Map<number, 'add' | 'modify'>
}

const diffField = StateField.define<DiffState>({
  create(state) {
    // Initialize baseline from document content — identical = no changes shown
    return { baseline: state.doc.toString().split('\n'), changes: new Map() }
  },
  update(value, tr) {
    let newBaseline = value.baseline
    let baselineChanged = false

    for (const effect of tr.effects) {
      if (effect.is(setBaseline)) {
        newBaseline = effect.value.split('\n')
        baselineChanged = true
      }
    }

    if (!baselineChanged && !tr.docChanged) return value

    const currentLines = tr.state.doc.toString().split('\n')

    // Skip for very large documents
    if (currentLines.length > 1000 || newBaseline.length > 1000) {
      return { baseline: newBaseline, changes: new Map() }
    }

    const changes = computeChanges(newBaseline, currentLines)
    return { baseline: newBaseline, changes }
  },
})

const diffGutter = gutter({
  class: 'cm-diff-gutter',
  lineMarker(view, line) {
    const { changes } = view.state.field(diffField)
    const lineNum = view.state.doc.lineAt(line.from).number - 1
    const type = changes.get(lineNum)
    if (type === 'add') return addedMarker
    if (type === 'modify') return modifiedMarker
    return null
  },
  lineMarkerChange(update) {
    return update.startState.field(diffField) !== update.state.field(diffField)
  },
})

const diffTheme = EditorView.baseTheme({
  '.cm-diff-gutter': { width: '4px', marginRight: '2px' },
  '.cm-diff-gutter .cm-gutterElement': { padding: '0' },
  '.cm-diff-added': {
    width: '3px',
    height: '100%',
    background: '#22c55e',
    borderRadius: '1px',
  },
  '.cm-diff-modified': {
    width: '3px',
    height: '100%',
    background: '#3b82f6',
    borderRadius: '1px',
  },
})

/** CodeMirror extension: gutter showing changed lines vs baseline. */
export function gutterDiffExtension() {
  return [diffField, diffGutter, diffTheme]
}

// --- Diff algorithm ---

function computeChanges(
  oldLines: string[],
  newLines: string[],
): Map<number, 'add' | 'modify'> {
  const changes = new Map<number, 'add' | 'modify'>()

  if (oldLines.length === 0) {
    for (let i = 0; i < newLines.length; i++) changes.set(i, 'add')
    return changes
  }

  const n = oldLines.length
  const m = newLines.length

  // Quick path: identical content
  if (n === m) {
    let allSame = true
    for (let i = 0; i < n; i++) {
      if (oldLines[i] !== newLines[i]) { allSame = false; break }
    }
    if (allSame) return changes
  }

  // LCS via DP to find which new lines match old lines
  const dp: number[][] = Array.from({ length: n + 1 }, () => new Array(m + 1).fill(0))

  for (let i = 1; i <= n; i++) {
    for (let j = 1; j <= m; j++) {
      if (oldLines[i - 1] === newLines[j - 1]) {
        dp[i]![j] = dp[i - 1]![j - 1]! + 1
      } else {
        dp[i]![j] = Math.max(dp[i - 1]![j]!, dp[i]![j - 1]!)
      }
    }
  }

  // Backtrack: collect matched pairs (oldIdx, newIdx)
  // Prefer consuming old lines on ties (>=) for better hunk alignment
  const matchedNew = new Set<number>()
  const matchedOld = new Set<number>()
  let i = n, j = m
  while (i > 0 && j > 0) {
    if (oldLines[i - 1] === newLines[j - 1]) {
      matchedNew.add(j - 1)
      matchedOld.add(i - 1)
      i--; j--
    } else if (dp[i - 1]![j]! >= dp[i]![j - 1]!) {
      i--
    } else {
      j--
    }
  }

  // Build edit ops to distinguish add vs modify
  // Walk both sequences, grouping unmatched runs into hunks
  let oi = 0, ni = 0
  while (oi < n || ni < m) {
    // Skip matched lines
    if (oi < n && ni < m && matchedOld.has(oi) && matchedNew.has(ni)) {
      oi++; ni++; continue
    }

    // Collect a hunk of consecutive unmatched lines
    const delStart = oi
    const insStart = ni
    while (oi < n && !matchedOld.has(oi)) oi++
    while (ni < m && !matchedNew.has(ni)) ni++
    const delCount = oi - delStart
    const insCount = ni - insStart

    // Pair up: lines that replace old lines are "modify", extra are "add"
    for (let k = 0; k < insCount; k++) {
      changes.set(insStart + k, k < delCount ? 'modify' : 'add')
    }
  }

  return changes
}
