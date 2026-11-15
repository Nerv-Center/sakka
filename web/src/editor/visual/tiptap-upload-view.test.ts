import { afterEach, describe, expect, it } from 'vitest'
import { Editor } from '@tiptap/core'
import { MediaUploadError } from './editor-host'
import { attachVisualEditor } from './tiptap-adapter'
import { visualExtensions } from './tiptap-presentation'
import { testLabels, testMedia } from './test-labels'
import { projectionFixture } from './test-projections'
import { createSourceSession } from './source-session'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import { uploadDecorations } from './tiptap-upload-view'
import type { UploadSlot } from './media-uploads'

const cleanups: (() => void)[] = []
afterEach(() => { for (const cleanup of cleanups.splice(0)) cleanup() })

/** The writing view of `First\n\nSecond` showing the given placeholders and drop line. */
function show(slots: UploadSlot[], dropAt?: number) {
  const { body, projection } = projectionFixture('two-paragraphs')
  const editor = new Editor({ element: document.body.appendChild(document.createElement('div')), extensions: visualExtensions({ labels: testLabels, media: testMedia }), content: '', injectCSS: false })
  const bridge = attachVisualEditor(editor, createSourceSession(documentFixture(body)), () => projection)
  editor.view.setProps({ decorations: () => uploadDecorations(bridge.frame, slots, dropAt, testLabels) })
  cleanups.push(() => { bridge.destroy(); editor.destroy() })
  return editor.view.dom
}
const slot = (value: Partial<UploadSlot>): UploadSlot => ({ id: '1', file: new File(['x'], 'cat.png', { type: 'image/png' }), at: 7, status: 'uploading', loaded: 0, total: 0, ...value })
/** The top-level children of the view: a paragraph's text, or a widget's class. */
const order = (dom: Element) => [...dom.children].map(child => child.tagName === 'P' ? child.textContent : [...child.classList].filter(name => name !== 'ProseMirror-widget').join(' '))

describe('uploadDecorations', () => {
  it('shows name, progress bar and percentage', () => {
    const dom = show([slot({ loaded: 40, total: 100 })])
    const placeholder = dom.querySelector('[role="status"]')!
    expect(placeholder.querySelector('.visual-upload-name')!.textContent).toBe('cat.png')
    const progress = placeholder.querySelector('progress')!
    expect(progress.value).toBe(40)
    expect(progress.max).toBe(100)
    expect(progress.getAttribute('aria-label')).toBe('cat.png')
    expect(placeholder.textContent).toContain('40%')
    expect(placeholder.getAttribute('contenteditable')).toBe('false')
    expect(order(dom)).toEqual(['First', 'visual-upload', 'Second'])
  })
  it('shows 0% before the size is known, and the name the upload asked for', () => {
    const dom = show([slot({ name: 'sunset view.jpg', file: new File(['x'], 'image.png') })])
    expect(dom.querySelector('progress')!.value).toBe(0)
    expect(dom.querySelector('[role="status"]')!.textContent).toContain('0%')
    expect(dom.querySelector('.visual-upload-name')!.textContent).toBe('sunset view.jpg')
  })
  it('shows the failure with Retry and Remove', () => {
    const dom = show([slot({ status: 'failed', error: new MediaUploadError('too_large') }), slot({ id: '2', at: 13, status: 'failed', error: new MediaUploadError('server', 'Quota reached') })])
    const [first, second] = [...dom.querySelectorAll('[role="alert"]')]
    expect(first!.querySelector('.visual-upload-message')!.textContent).toBe('Upload failed: the file is too large.')
    expect([...first!.querySelectorAll('button')].map(button => [button.textContent, button.dataset.uploadAction, button.dataset.uploadId])).toEqual([['Retry', 'retry', '1'], ['Remove', 'remove', '1']])
    expect(first!.querySelector('progress')).toBeNull()
    expect(second!.querySelector('.visual-upload-message')!.textContent).toBe('Upload failed: Quota reached.')
    expect(order(dom)).toEqual(['First', 'visual-upload visual-upload-failed', 'Second', 'visual-upload visual-upload-failed'])
  })
  it('shows the drop line between blocks', () => {
    const dom = show([slot({})], 7)
    const line = dom.querySelector('.visual-drop-line')!
    expect(line.textContent).toBe('Drop to upload')
    expect(order(dom)).toEqual(['First', 'visual-drop-line', 'visual-upload', 'Second'])
    expect(order(show([], 0))).toEqual(['visual-drop-line', 'First', 'Second'])
  })
})
