// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { defineComponent, nextTick } from 'vue'
import { useEditorPreviewLayout } from './useEditorPreviewLayout'
import { STORAGE_KEYS } from '@/utils/storage-keys'

let narrow = false
let notify: () => void
const remove = vi.fn()
beforeEach(() => {
  narrow = false
  const storage = new Map<string, string>()
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => storage.set(key, value),
  })
  remove.mockClear()
  vi.stubGlobal('matchMedia', vi.fn(() => ({
    get matches() { return narrow },
    addEventListener: (_: string, callback: () => void) => { notify = callback },
    removeEventListener: remove,
  })))
})
afterEach(() => vi.unstubAllGlobals())

function setup() {
  let state!: ReturnType<typeof useEditorPreviewLayout>
  const wrapper = mount(defineComponent({ setup() { state = useEditorPreviewLayout(); return () => null } }))
  return { state, wrapper }
}

describe('responsive preview layout', () => {
  it('uses full width on mobile and restores split without changing stored preferences', async () => {
    localStorage.setItem(STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT, 'split')
    const { state, wrapper } = setup()
    expect(state.previewLayout.value).toBe('split')
    narrow = true; notify(); await nextTick()
    expect(state.previewLayout.value).toBe('tab')
    expect(state.isCompactEditor.value).toBe(true)
    expect(localStorage.getItem(STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT)).toBe('split')
    narrow = false; notify(); await nextTick()
    expect(state.previewLayout.value).toBe('split')
    wrapper.unmount()
    expect(remove).toHaveBeenCalledWith('change', notify)
  })

  it('applies settings changes made while narrow when returning to desktop', async () => {
    narrow = true
    const { state, wrapper } = setup()
    localStorage.setItem(STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT, 'tab')
    state.syncPreviewLayout()
    narrow = false; notify(); await nextTick()
    expect(state.previewLayout.value).toBe('tab')
    localStorage.setItem(STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT, 'split')
    state.syncPreviewLayout()
    expect(state.previewLayout.value).toBe('split')
    wrapper.unmount()
  })

  it('uses split for a missing or invalid desktop preference', () => {
    localStorage.setItem(STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT, 'unsupported')
    const { state, wrapper } = setup()
    expect(state.previewLayout.value).toBe('split')
    wrapper.unmount()
  })
})
