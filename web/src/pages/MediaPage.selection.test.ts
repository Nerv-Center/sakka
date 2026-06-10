/**
 * Unit tests for MediaPage bulk selection logic.
 * Extracted from E2E tests — this is pure Set<string> manipulation
 * that doesn't need a real browser.
 */
import { describe, it, expect } from 'vitest'

interface MediaEntry { filename: string }

// Replicate the selectFile logic from MediaPage.vue
function selectFile(
  state: { bulkSelected: Set<string>; lastClickedIndex: number; selectMode: boolean; selected: string | null },
  files: MediaEntry[],
  filename: string,
  modifiers: { ctrl?: boolean; shift?: boolean } = {},
) {
  const idx = files.findIndex(f => f.filename === filename)
  if (idx < 0) return

  if (modifiers.ctrl) {
    state.selectMode = true
    if (state.bulkSelected.has(filename)) {
      state.bulkSelected.delete(filename)
    } else {
      state.bulkSelected.add(filename)
    }
    state.lastClickedIndex = idx
    state.selected = null
  } else if (modifiers.shift && state.lastClickedIndex >= 0) {
    state.selectMode = true
    const start = Math.min(state.lastClickedIndex, idx)
    const end = Math.max(state.lastClickedIndex, idx)
    for (let i = start; i <= end; i++) {
      state.bulkSelected.add(files[i]!.filename)
    }
    state.selected = null
  } else if (state.selectMode) {
    if (state.bulkSelected.has(filename)) {
      state.bulkSelected.delete(filename)
    } else {
      state.bulkSelected.add(filename)
    }
    state.lastClickedIndex = idx
  } else {
    state.selected = state.selected === filename ? null : filename
    state.lastClickedIndex = idx
  }
}

function selectAllVisible(state: { bulkSelected: Set<string>; selectMode: boolean }, files: MediaEntry[]) {
  state.selectMode = true
  for (const f of files) state.bulkSelected.add(f.filename)
}

function deselectAll(state: { bulkSelected: Set<string>; selectMode: boolean }) {
  state.bulkSelected.clear()
  state.selectMode = false
}

function makeState() {
  return { bulkSelected: new Set<string>(), lastClickedIndex: -1, selectMode: false, selected: null as string | null }
}

const files: MediaEntry[] = [
  { filename: 'bulk-a.png' },
  { filename: 'bulk-b.png' },
  { filename: 'bulk-c.png' },
]

describe('Media bulk selection', () => {
  it('Ctrl+Click toggles selection and enters bulk mode', () => {
    const s = makeState()

    // Ctrl+Click first file
    selectFile(s, files, 'bulk-a.png', { ctrl: true })
    expect(s.bulkSelected.size).toBe(1)
    expect(s.bulkSelected.has('bulk-a.png')).toBe(true)
    expect(s.selectMode).toBe(true)
    expect(s.selected).toBeNull()

    // Ctrl+Click second file — adds to selection
    selectFile(s, files, 'bulk-b.png', { ctrl: true })
    expect(s.bulkSelected.size).toBe(2)

    // Ctrl+Click first again — deselects it
    selectFile(s, files, 'bulk-a.png', { ctrl: true })
    expect(s.bulkSelected.size).toBe(1)
    expect(s.bulkSelected.has('bulk-a.png')).toBe(false)
    expect(s.bulkSelected.has('bulk-b.png')).toBe(true)
  })

  it('Shift+Click range selects from anchor to target', () => {
    const s = makeState()

    // Ctrl+Click first to set anchor
    selectFile(s, files, 'bulk-a.png', { ctrl: true })
    expect(s.lastClickedIndex).toBe(0)

    // Shift+Click last — selects a, b, c
    selectFile(s, files, 'bulk-c.png', { shift: true })
    expect(s.bulkSelected.size).toBe(3)
    expect(s.bulkSelected.has('bulk-a.png')).toBe(true)
    expect(s.bulkSelected.has('bulk-b.png')).toBe(true)
    expect(s.bulkSelected.has('bulk-c.png')).toBe(true)
  })

  it('Escape (deselectAll) clears all selections', () => {
    const s = makeState()
    selectFile(s, files, 'bulk-a.png', { ctrl: true })
    selectFile(s, files, 'bulk-b.png', { ctrl: true })
    expect(s.bulkSelected.size).toBe(2)

    deselectAll(s)
    expect(s.bulkSelected.size).toBe(0)
    expect(s.selectMode).toBe(false)
  })

  it('selectAllVisible selects all files', () => {
    const s = makeState()
    selectAllVisible(s, files)
    expect(s.bulkSelected.size).toBe(3)
    expect(s.selectMode).toBe(true)
  })

  it('deselectAll after selectAll clears everything', () => {
    const s = makeState()
    selectAllVisible(s, files)
    expect(s.bulkSelected.size).toBe(3)

    deselectAll(s)
    expect(s.bulkSelected.size).toBe(0)
  })

  it('plain click in normal mode selects single file (detail panel)', () => {
    const s = makeState()
    selectFile(s, files, 'bulk-a.png')
    expect(s.selected).toBe('bulk-a.png')
    expect(s.bulkSelected.size).toBe(0)

    // Click same file again — deselects
    selectFile(s, files, 'bulk-a.png')
    expect(s.selected).toBeNull()
  })

  it('plain click in select mode toggles bulk selection', () => {
    const s = makeState()
    // Enter select mode via Ctrl+Click
    selectFile(s, files, 'bulk-a.png', { ctrl: true })
    expect(s.selectMode).toBe(true)

    // Plain click now toggles in bulk mode
    selectFile(s, files, 'bulk-b.png')
    expect(s.bulkSelected.size).toBe(2)

    // Plain click again deselects
    selectFile(s, files, 'bulk-b.png')
    expect(s.bulkSelected.size).toBe(1)
  })

  it('bulk mode computed is true when selection is non-empty', () => {
    const s = makeState()
    expect(s.bulkSelected.size > 0).toBe(false)

    selectFile(s, files, 'bulk-a.png', { ctrl: true })
    expect(s.bulkSelected.size > 0).toBe(true)
  })
})
