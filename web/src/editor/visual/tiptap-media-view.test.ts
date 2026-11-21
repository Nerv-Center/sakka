import { afterEach, expect, it, vi } from 'vitest'
import { Editor } from '@tiptap/core'
import { NodeSelection, TextSelection } from '@tiptap/pm/state'
import { attachVisualEditor } from './tiptap-adapter'
import { samePresentation } from './tiptap-presentation'
import { mediaAttributes } from './media-attributes'
import { visualExtensions } from './tiptap-presentation'
import { testLabels } from './test-labels'
import { projectionFixture } from './test-projections'
import { isProjection } from './projection-validation'
import { tableSession } from './table-test-fixtures'
import { deferred } from '../../composables/visual-post/test-fixtures'
import { MediaUploadError, type EditorMediaOperations } from './editor-host'
import type { MediaArgument, MediaDetails, MediaValue, Projection } from './types'

const live: (() => void)[] = []
afterEach(() => { for (const stop of live.splice(0)) stop(); vi.restoreAllMocks() })

function operations(urls: Record<string, string> = {}, extra: Partial<EditorMediaOperations> = {}) {
  return { list: vi.fn(async () => []), resolve: vi.fn(async (name: string) => urls[name]), upload: vi.fn(async () => { throw new MediaUploadError('server') }), ...extra }
}
function show(name: string, media: EditorMediaOperations, change?: (projection: Projection) => void) {
  const { body, projection } = projectionFixture(name)
  const shown = structuredClone(projection)
  change?.(shown)
  return showProjection(body, shown, media)
}
function showProjection(body: string, projection: Projection, media: EditorMediaOperations) {
  const session = tableSession(body)
  const editor = new Editor({ element: document.body.appendChild(document.createElement('div')), extensions: visualExtensions({ labels: testLabels, media }), content: '', injectCSS: false, enableInputRules: false, enablePasteRules: false })
  const bridge = attachVisualEditor(editor, session, () => projection)
  live.push(() => { const element = editor.options.element as HTMLElement; bridge.destroy(); editor.destroy(); element.remove() })
  const block = () => editor.view.dom.querySelector<HTMLElement>('.visual-media')!
  return { editor, session, bridge, block }
}
const settle = () => new Promise(resolve => setTimeout(resolve, 0))
function rename(value: string) {
  return (projection: Projection) => { const node = projection.nodes[1]!; if (node.kind === 'editable' && node.media) node.media.source.value = value }
}

it('shows an image at its width and alignment with its caption', async () => {
  const media = operations({ 'a.jpg': '/media/a.jpg', 'cat.jpg': '/media/cat.jpg' })
  const { editor, block } = show('media-image', media)
  expect(editor.state.doc.child(0).type.name).toBe('sourceMedia')
  const figure = block(), frame = figure.querySelector<HTMLElement>('.visual-media-frame')!
  expect(figure.tagName).toBe('FIGURE')
  expect(figure.contentEditable).toBe('false')
  expect(frame.style.width).toBe('50%')
  expect([frame.style.marginLeft, frame.style.marginRight]).toEqual(['auto', 'auto'])
  // Pending: the frame keeps a 16:9 box and draws no picture.
  expect(frame.style.aspectRatio).toBe('16 / 9')
  expect(frame.querySelector('img')).toBeNull()
  expect(media.resolve).toHaveBeenCalledWith('a.jpg', expect.any(AbortSignal))
  await settle()
  const image = frame.querySelector('img')!
  expect(image.getAttribute('src')).toBe('/media/a.jpg')
  expect(image.alt).toBe('A cat')
  image.dispatchEvent(new Event('load'))
  expect(image.hidden).toBe(false)
  expect(frame.style.aspectRatio).toBe('')
  expect(figure.querySelector('figcaption')).toBeNull()

  const captioned = show('media-caption-content', media).block(), captionFrame = captioned.querySelector<HTMLElement>('.visual-media-frame')!
  expect(captionFrame.style.width).toBe('100%')
  expect([captionFrame.style.marginLeft, captionFrame.style.marginRight]).toEqual(['', ''])
  expect(captioned.querySelector('figcaption')!.textContent).toBe("Karen's cat")
})

it('shows the first frame of a video with a play icon', async () => {
  const play = vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined)
  const media = operations({ 'clip.mp4': '/media/clip.mp4' })
  const figure = show('media-video', media).block()
  await settle()
  const video = figure.querySelector('video')!
  expect(video.getAttribute('src')).toBe('/media/clip.mp4')
  expect(video.preload).toBe('metadata')
  expect(video.muted).toBe(true)
  expect(video.controls).toBe(false)
  expect(video.autoplay).toBe(false)
  expect(figure.querySelector('.i-carbon-play-filled-alt')!.getAttribute('aria-hidden')).toBe('true')
  expect(figure.querySelector('figcaption')!.textContent).toBe('Clip')
  expect(play).not.toHaveBeenCalled()
})

it('tells a video the library does not have from one that could not load', async () => {
  const missing = show('media-video', operations()).block()
  await settle()
  expect(missing.textContent).toContain('Video not found: clip.mp4')

  const failed = show('media-video', operations({ 'clip.mp4': '/media/clip.mp4' })).block()
  await settle()
  failed.querySelector('video')!.dispatchEvent(new Event('error'))
  expect(failed.querySelector('video')).toBeNull()
  expect(failed.textContent).toContain('Could not load video: clip.mp4')
  expect(failed.textContent).not.toContain('not found')

  const rejected = show('media-video', operations({}, { resolve: vi.fn(async () => { throw new Error('offline') }) })).block()
  await settle()
  expect(rejected.querySelector('.i-carbon-image')).not.toBeNull()
  expect(rejected.textContent).toContain('Could not load video: clip.mp4')
})

it('releases the video file when its view is destroyed', async () => {
  const { editor, bridge, block } = show('media-video', operations({ 'clip.mp4': '/media/clip.mp4' }))
  await settle()
  const video = block().querySelector('video')!
  const load = vi.spyOn(video, 'load').mockImplementation(() => {})
  bridge.destroy(); editor.destroy()
  expect(video.hasAttribute('src')).toBe(false)
  expect(load).toHaveBeenCalled()
})

it('loads pictures and videos with no referrer', async () => {
  const image = show('media-image', operations({ 'a.jpg': 'https://example.com/a.jpg' })).block()
  const video = show('media-video', operations({ 'clip.mp4': 'https://example.com/clip.mp4' })).block()
  await settle()
  expect(image.querySelector('img')!.referrerPolicy).toBe('no-referrer')
  expect(video.querySelector('video')!.getAttribute('referrerpolicy')).toBe('no-referrer')
})

it('shows a YouTube frame with the link as title when the host has no title', async () => {
  const media = operations()
  const frame = show('media-youtube', media).block().querySelector<HTMLElement>('[role="img"]')!
  expect(frame.getAttribute('aria-label')).toBe('YouTube video: https://youtu.be/x')
  expect(frame.querySelector('.visual-youtube-title')!.textContent).toBe('https://youtu.be/x')
  expect(frame.querySelector('.visual-youtube-name')!.textContent).toBe('YouTube')
  expect(frame.querySelector('.visual-youtube-play .i-carbon-play-filled-alt')).not.toBeNull()
  expect(frame.style.width).toBe('80%')
  expect(media.resolve).not.toHaveBeenCalled()
  expect(document.querySelector('iframe, img, video')).toBeNull()

  const titled = show('media-youtube', operations({}, { videoTitle: vi.fn(async () => 'Walking the east wing') }), rename('https://youtu.be/dQw4w9WgXcQ')).block()
  await settle()
  expect(titled.querySelector('[role="img"]')!.getAttribute('aria-label')).toBe('YouTube video: Walking the east wing')
  expect(titled.querySelector('.visual-youtube-title')!.textContent).toBe('Walking the east wing')

  const videoTitle = vi.fn(async () => undefined)
  show('media-youtube', operations({}, { videoTitle }), rename('https://www.youtube.com/watch?v=dQw4w9WgXcQ'))
  expect(videoTitle).toHaveBeenCalledWith('dQw4w9WgXcQ', expect.any(AbortSignal))
})

it('asks for the title of a bare video id', () => {
  const videoTitle = vi.fn(async () => undefined)
  show('media-youtube', operations({}, { videoTitle }), rename('dQw4w9WgXcQ'))
  expect(videoTitle).toHaveBeenCalledWith('dQw4w9WgXcQ', expect.any(AbortSignal))
})

it('asks for the title of a youtu.be link by its video id', () => {
  const videoTitle = vi.fn(async () => undefined)
  show('media-youtube', operations({}, { videoTitle }), rename('https://youtu.be/dQw4w9WgXcQ?si=x'))
  expect(videoTitle).toHaveBeenCalledWith('dQw4w9WgXcQ', expect.any(AbortSignal))
})

it('asks no title for a link that names no YouTube video and shows the link as written', () => {
  const videoTitle = vi.fn(async () => 'Not this')
  for (const source of ['https://youtu.be/x', 'https://vimeo.com/123', 'https://evil.example/youtube.com/watch?v=dQw4w9WgXcQ']) {
    const frame = show('media-youtube', operations({}, { videoTitle }), rename(source)).block().querySelector<HTMLElement>('[role="img"]')!
    expect(frame.querySelector('.visual-youtube-title')!.textContent).toBe(source)
  }
  expect(videoTitle).not.toHaveBeenCalled()
})

it('shows the name of an image the library does not have', async () => {
  const figure = show('media-image', operations(), rename('old-cat.jpg')).block()
  await settle()
  expect(figure.querySelector('img')).toBeNull()
  expect(figure.querySelector('.i-carbon-image')!.getAttribute('aria-hidden')).toBe('true')
  expect(figure.textContent).toContain('Image not found: old-cat.jpg')

  const failed = show('media-image', operations({ 'a.jpg': '/media/a.jpg' })).block()
  await settle()
  failed.querySelector('img')!.dispatchEvent(new Event('error'))
  expect(failed.querySelector('img')).toBeNull()
  expect(failed.textContent).toContain('Could not load image: a.jpg')
  expect(failed.textContent).not.toContain('not found')

  const rejected = show('media-image', operations({}, { resolve: vi.fn(async () => { throw new Error('offline') }) })).block()
  await settle()
  expect(rejected.querySelector('.i-carbon-image')).not.toBeNull()
  expect(rejected.textContent).toContain('Could not load image: a.jpg')
  expect(rejected.textContent).not.toContain('not found')
})

it('fills in the media defaults and clamps the width', () => {
  const details = (...args: [MediaArgument['name'], MediaValue][]): MediaDetails => ({ call: 'media', kind: 'image', source: { value: 'a.jpg', valueRange: { from: 7, to: 14 } }, appendAt: 14,
    arguments: args.map(([name, value]) => ({ name, value, range: { from: 0, to: 0 }, valueRange: { from: 0, to: 0 }, removeRange: { from: 0, to: 0 } })) })
  const shown = (...args: [MediaArgument['name'], MediaValue][]) => { const { align, widthPercent, alt, caption } = mediaAttributes(3, details(...args)); return { align, widthPercent, alt, caption } }
  expect(shown()).toEqual({ align: 'left', widthPercent: null, alt: '', caption: null })
  expect(shown(['align', { kind: 'align', value: 'right' }]).align).toBe('right')
  expect(shown(['align', { kind: 'string', value: 'center' }]).align).toBe('center')
  expect(shown(['width', { kind: 'length', value: 300, unit: 'pt' }]).widthPercent).toBeNull()
  expect(shown(['width', { kind: 'auto' }]).widthPercent).toBeNull()
  expect(shown(['width', { kind: 'string', value: '60%' }]).widthPercent).toBeNull()
  expect(shown(['width', { kind: 'ratio', percent: 150 }]).widthPercent).toBe(100)
  expect(shown(['caption', { kind: 'none' }]).caption).toBeNull()
})

it('compares media blocks by what they show, not by their index', () => {
  const { editor } = show('media-image', operations())
  const node = editor.state.doc.child(0), type = editor.schema.nodes.sourceMedia!
  expect(samePresentation(node, type.create({ ...node.attrs, block: 7 }))).toBe(true)
  expect(samePresentation(node, type.create({ ...node.attrs, source: 'b.jpg' }))).toBe(false)
  expect(samePresentation(node, type.create({ ...node.attrs, widthPercent: 80 }))).toBe(false)
})

it('selects the block on click and does not play', async () => {
  const play = vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined)
  const { editor, session, block } = show('media-video', operations({ 'clip.mp4': '/media/clip.mp4' }))
  await settle()
  const before = session.snapshot().document.body
  block().querySelector('video')!.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true, button: 0 }))
  block().querySelector('video')!.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, button: 0 }))
  const selected = editor.state.selection
  expect(selected).toBeInstanceOf(NodeSelection)
  expect((selected as NodeSelection).node.type.name).toBe('sourceMedia')
  expect(play).not.toHaveBeenCalled()
  expect(session.snapshot().document.body).toBe(before)
})

it('aborts its pending resolve when the view is destroyed, and resolves again when the source changes', async () => {
  const pending = deferred<string | undefined>(), signals: AbortSignal[] = []
  const media = operations({}, { resolve: vi.fn((_: string, signal?: AbortSignal) => { signals.push(signal!); return pending.promise }) })
  const { editor, bridge, block } = show('media-image', media)
  const figure = block()
  bridge.destroy(); editor.destroy()
  expect(signals[0]!.aborted).toBe(true)
  pending.resolve('/media/a.jpg'); await settle()
  expect(figure.querySelector('img')).toBeNull()
  expect(figure.textContent).not.toContain('not found')

  const resolve = vi.fn(async (name: string) => `/media/${name}`)
  const { body, projection } = projectionFixture('media-image')
  const shown = showProjection(body, projection, operations({}, { resolve }))
  await settle()
  const next = shown.editor.state.tr.setNodeMarkup(0, undefined, { ...shown.editor.state.doc.child(0).attrs, source: 'b.jpg' })
  shown.editor.view.updateState(shown.editor.state.apply(next))
  await settle()
  expect(resolve.mock.calls.map(call => call[0])).toEqual(['a.jpg', 'b.jpg'])
  expect(shown.block().querySelector('img')!.getAttribute('src')).toBe('/media/b.jpg')
})

it('keeps a media block through a heading command on the paragraph before it', () => {
  const { body: mediaBody, projection: mediaProjection } = projectionFixture('media-image')
  const shift = 7, body = 'First\n\n' + mediaBody
  const moved = JSON.parse(JSON.stringify(mediaProjection), (key, value) => typeof value === 'number' && ['from', 'to', 'appendAt', 'itemsEnd', 'tableInsertionEnd'].includes(key) ? value + shift : value) as Projection
  const projection: Projection = { ...moved, byteLength: moved.byteLength + shift,
    nodes: [{ kind: 'editable', range: { from: 0, to: 5 }, text: 'First' }, { kind: 'opaque', range: { from: 5, to: 7 }, reason: 'unsupported_syntax' }, ...moved.nodes] }
  expect(isProjection(projection)).toBe(true)
  const { editor, bridge, session } = showProjection(body, projection, operations())
  editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, 2)))
  expect(bridge.run({ kind: 'heading', level: 1 })).toBe(true)
  expect(session.snapshot().document.body).toBe('= First\n\n' + mediaBody)
  expect(editor.view.dom.querySelector('.visual-media')).not.toBeNull()
})
