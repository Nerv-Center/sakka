import { describe, it, expect, beforeEach } from 'vitest'
import { useEditorKind } from './useEditorKind'
import { useEditorState } from './useEditorState'
import type { SpaceInfo } from '@/api/types'

const state = useEditorState()

function space(slug: string, space_type: string): SpaceInfo {
  return {
    slug,
    name: slug,
    description: null,
    theme: null,
    space_type,
    layout: null,
    cover: null,
    cover_display: null,
    cover_remix_id: null,
    visibility: 'public',
    default_visibility: null,
    default_license: null,
    backend_name: null,
    git_remote: null,
  }
}

beforeEach(() => {
  state.reset()
})

describe('useEditorKind', () => {
  it('returns blog when no space is selected', () => {
    const { kind, isBlogMode } = useEditorKind()
    expect(kind.value).toBe('blog')
    expect(isBlogMode.value).toBe(true)
  })

  it('returns blog when selected space has space_type=blog', () => {
    state.allSpaces.value = [space('b', 'blog')]
    state.selectedSpace.value = 'b'
    const { kind, isBlogMode, isNotesMode } = useEditorKind()
    expect(kind.value).toBe('blog')
    expect(isBlogMode.value).toBe(true)
    expect(isNotesMode.value).toBe(false)
  })

  it('returns notes when selected space has space_type=notes', () => {
    state.allSpaces.value = [space('n', 'notes')]
    state.selectedSpace.value = 'n'
    const { kind, isNotesMode, isBlogMode } = useEditorKind()
    expect(kind.value).toBe('notes')
    expect(isNotesMode.value).toBe(true)
    expect(isBlogMode.value).toBe(false)
  })

  it('returns wiki when selected space has space_type=wiki', () => {
    state.allSpaces.value = [space('w', 'wiki')]
    state.selectedSpace.value = 'w'
    const { kind, isWikiMode } = useEditorKind()
    expect(kind.value).toBe('wiki')
    expect(isWikiMode.value).toBe(true)
  })

  it('falls back to blog when space has an unknown space_type', () => {
    state.allSpaces.value = [space('x', 'unknown_type')]
    state.selectedSpace.value = 'x'
    const { kind, isBlogMode } = useEditorKind()
    expect(kind.value).toBe('blog')
    expect(isBlogMode.value).toBe(true)
  })

  it('falls back to blog when selected space is not in allSpaces', () => {
    state.allSpaces.value = [space('a', 'notes')]
    state.selectedSpace.value = 'b'
    const { kind } = useEditorKind()
    expect(kind.value).toBe('blog')
  })

  it('flips reactively when selectedSpace changes between kinds', () => {
    state.allSpaces.value = [space('b', 'blog'), space('n', 'notes')]
    const { kind } = useEditorKind()
    state.selectedSpace.value = 'b'
    expect(kind.value).toBe('blog')
    state.selectedSpace.value = 'n'
    expect(kind.value).toBe('notes')
  })

  // ── isLiveMode: notes ∪ wiki (the "always-live" predicate) ─────────────

  it('isLiveMode is true for notes', () => {
    state.allSpaces.value = [space('n', 'notes')]
    state.selectedSpace.value = 'n'
    const { isLiveMode } = useEditorKind()
    expect(isLiveMode.value).toBe(true)
  })

  it('isLiveMode is true for wiki', () => {
    state.allSpaces.value = [space('w', 'wiki')]
    state.selectedSpace.value = 'w'
    const { isLiveMode } = useEditorKind()
    expect(isLiveMode.value).toBe(true)
  })

  it('isLiveMode is false for blog (draft-model kind)', () => {
    state.allSpaces.value = [space('b', 'blog')]
    state.selectedSpace.value = 'b'
    const { isLiveMode } = useEditorKind()
    expect(isLiveMode.value).toBe(false)
  })

  it('isLiveMode falls back to false when no space is selected', () => {
    const { isLiveMode } = useEditorKind()
    expect(isLiveMode.value).toBe(false)
  })
})
