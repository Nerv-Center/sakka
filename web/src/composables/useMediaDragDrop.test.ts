import { beforeEach, describe, expect, it, vi } from 'vitest'
import { shallowRef } from 'vue'
import type { EditorView } from '@codemirror/view'
import { uploadMedia } from '@/api/media'
import type { MediaEntry } from '@/api/types'
import { useMediaDragDrop } from './useMediaDragDrop'

vi.mock('@/api/media', () => ({ uploadMedia: vi.fn() }))

function editor() {
  return { posAtCoords: vi.fn(() => 4), state: { selection: { main: { from: 0 } } }, dispatch: vi.fn(), focus: vi.fn() }
}
function drop(): DragEvent {
  const files = [new File(['x'], 'clip.mp4', { type: 'video/mp4' })]
  return { preventDefault: vi.fn(), clientX: 1, clientY: 2, dataTransfer: { files, types: ['Files'] } } as unknown as DragEvent
}

describe('useMediaDragDrop', () => {
  beforeEach(() => vi.mocked(uploadMedia).mockReset())

  it('inserts the stored files and reports the upload', async () => {
    vi.mocked(uploadMedia).mockResolvedValueOnce([{ name: 'blog/clip.mp4', url: '/media/blog/clip.mp4' } as MediaEntry])
    const view = editor(), onUploaded = vi.fn(), onUploadError = vi.fn()
    const { onEditorDrop } = useMediaDragDrop(shallowRef<EditorView | null>(view as unknown as EditorView), shallowRef('blog'), onUploaded, undefined, onUploadError)
    await onEditorDrop(drop())
    expect(view.dispatch).toHaveBeenCalledWith(expect.objectContaining({ changes: { from: 4, insert: '#media("/media/blog/clip.mp4")' } }))
    expect(onUploaded).toHaveBeenCalledTimes(1)
    expect(onUploadError).not.toHaveBeenCalled()
  })

  it('reports a refusal, inserts nothing and still reports the upload', async () => {
    const refusal = new Error('Could not upload clip.mp4: your upload limit is reached, 1.9 GB of 2.0 GB used. This file is 48.2 MB.')
    vi.mocked(uploadMedia).mockRejectedValueOnce(refusal)
    const view = editor(), onUploaded = vi.fn(), onUploadError = vi.fn()
    const { onEditorDrop } = useMediaDragDrop(shallowRef<EditorView | null>(view as unknown as EditorView), shallowRef('blog'), onUploaded, undefined, onUploadError)
    await onEditorDrop(drop())
    expect(onUploadError).toHaveBeenCalledWith(refusal)
    expect(onUploaded).toHaveBeenCalledTimes(1)
    expect(view.dispatch).not.toHaveBeenCalled()
  })
})
