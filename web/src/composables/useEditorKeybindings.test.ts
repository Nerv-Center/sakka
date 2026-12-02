import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, enableAutoUnmount } from '@vue/test-utils'
import { computed, defineComponent, ref } from 'vue'
import { useEditorKeybindings } from './useEditorKeybindings'

const modalOpen = vi.hoisted(() => ({ value: false }))
vi.mock('@/utils/modal-dialog', () => ({ isModalDialogOpen: () => modalOpen.value }))

enableAutoUnmount(afterEach)

function setup() {
  const state = {
    showPreview: ref(true),
    focusMode: ref<null | 'editor' | 'preview'>('editor'),
    diffMode: ref(true),
    saveDraft: vi.fn(),
    updatePublished: vi.fn(),
    exitDiffMode: vi.fn(),
  }
  mount(defineComponent({
    setup() {
      useEditorKeybindings({
        isEditing: computed(() => true),
        isDirty: computed(() => true),
        postStatus: computed(() => 'draft'),
        ...state,
      })
      return () => null
    },
  }))
  return state
}

function press(init: KeyboardEventInit) {
  window.dispatchEvent(new KeyboardEvent('keydown', { cancelable: true, ...init }))
}

beforeEach(() => { modalOpen.value = false })

describe('useEditorKeybindings', () => {
  it('Escape leaves focus mode, then diff, then preview', () => {
    const state = setup()
    press({ key: 'Escape' })
    expect(state.focusMode.value).toBeNull()
    press({ key: 'Escape' })
    expect(state.exitDiffMode).toHaveBeenCalledTimes(1)
  })

  it('leaves Escape to an open modal dialog', () => {
    // The dialog closes on that Escape; the editor stays as it was.
    const state = setup()
    modalOpen.value = true
    press({ key: 'Escape' })
    expect(state.focusMode.value).toBe('editor')
    expect(state.exitDiffMode).not.toHaveBeenCalled()
    expect(state.showPreview.value).toBe(true)
  })

  it('still saves and toggles the preview while a modal dialog is open', () => {
    const state = setup()
    modalOpen.value = true
    press({ key: 's', ctrlKey: true })
    expect(state.saveDraft).toHaveBeenCalledTimes(1)
    press({ key: 'P', ctrlKey: true, shiftKey: true })
    expect(state.showPreview.value).toBe(false)
  })
})
