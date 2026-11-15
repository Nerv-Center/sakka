import { Node } from '@tiptap/core'
import type { Node as PMNode } from '@tiptap/pm/model'
import { NodeSelection } from '@tiptap/pm/state'
import type { EditorView, NodeView, ViewMutationRecord } from '@tiptap/pm/view'
import type { EditorMediaOperations } from './editor-host'
import type { WritingViewLabels } from './tiptap-presentation'
import type { MediaDetails, MediaValue } from './types'

export type MediaViewOptions = { media: EditorMediaOperations; labels: WritingViewLabels }
type Align = 'left' | 'center' | 'right'
/** What the view draws for a media block, with `sakka.typ`'s defaults filled in. */
export type MediaAttributes = {
  block: number; kind: MediaDetails['kind']; call: MediaDetails['call']; source: string
  alt: string; caption: string | null; align: Align; widthPercent: number | null
}

const aligns: readonly string[] = ['left', 'center', 'right']

export function mediaAttributes(block: number, media: MediaDetails): MediaAttributes {
  const value = (name: string): MediaValue | undefined => media.arguments.find(argument => argument.name === name)?.value
  const alt = value('alt'), caption = value('caption'), align = value('align'), width = value('width')
  return { block, kind: media.kind, call: media.call, source: media.source.value,
    alt: alt?.kind === 'string' ? alt.value : '',
    caption: caption?.kind === 'string' ? caption.value : caption?.kind === 'content' ? caption.text : null,
    // `sakka.typ` also takes the alignment as a string.
    align: (align?.kind === 'align' || align?.kind === 'string') && aligns.includes(align.value) ? align.value as Align : 'left',
    // Lengths, strings and `auto` show at the full column; a ratio shows at its percent.
    widthPercent: width?.kind === 'ratio' ? Math.min(100, Math.max(1, width.percent)) : null }
}

/** Media blocks are atoms: the view draws them and selects them, and never edits the source. */
export function mediaExtension(options: MediaViewOptions) {
  return Node.create({ name: 'sourceMedia', group: 'block', atom: true, isolating: true, selectable: true, draggable: false,
    addAttributes: () => ({ block: { default: 0 }, kind: { default: 'image' }, call: { default: 'media' }, source: { default: '' },
      alt: { default: '' }, caption: { default: null }, align: { default: 'left' }, widthPercent: { default: null } }),
    parseHTML: () => [{ tag: 'figure[data-source-media]' }],
    renderHTML: () => ['figure', { 'data-source-media': '', contenteditable: 'false' }],
    renderText: () => '\ufffc',
    addNodeView: () => ({ node, view, getPos }) => mediaView(node, view, getPos, options),
  })
}

/** The video id passed to `videoTitle`, from a YouTube link or a bare id. */
export function youtubeId(source: string): string {
  if (!source.includes('youtu')) return source
  const tail = source.includes('v=') ? source.split('v=').at(-1)! : source.split('/').at(-1)!
  return tail.split(/[&?]/)[0]!
}

function element<K extends keyof HTMLElementTagNameMap>(tag: K, className?: string): HTMLElementTagNameMap[K] {
  const created = document.createElement(tag)
  if (className) created.className = className
  return created
}
function icon(name: string): HTMLSpanElement {
  const span = element('span', name); span.setAttribute('aria-hidden', 'true'); return span
}

function mediaView(initial: PMNode, view: EditorView, getPos: () => number | undefined, options: MediaViewOptions): NodeView {
  const labels = options.labels
  let node = initial, controller: AbortController | undefined
  const attrs = () => node.attrs as MediaAttributes
  const dom = element('figure', 'visual-media'); dom.contentEditable = 'false'; dom.dataset.sourceMedia = ''
  const frame = element('div', 'visual-media-frame'), caption = element('figcaption')
  dom.append(frame)

  function layout() {
    const { kind, align, widthPercent, caption: text } = attrs()
    dom.dataset.kind = kind
    frame.style.width = `${widthPercent ?? 100}%`
    frame.style.marginLeft = align === 'left' ? '' : 'auto'
    frame.style.marginRight = align === 'center' ? 'auto' : ''
    caption.textContent = text ?? ''
    if (text) dom.append(caption); else caption.remove()
  }
  /** A video element keeps its file open until its source is dropped and reloaded. */
  function release() {
    for (const video of frame.querySelectorAll('video')) { video.removeAttribute('src'); video.load() }
  }
  function reset(signal: AbortSignal) {
    release(); frame.replaceChildren(); frame.removeAttribute('role'); frame.removeAttribute('aria-label')
    frame.classList.remove('visual-youtube'); frame.style.aspectRatio = '16 / 9'
    frame.dataset.state = 'pending'
    return () => !signal.aborted
  }
  /** `missing` when the library has no such file; `failed` when it could not be asked or the file did not load. */
  function unavailable(reason: 'missing' | 'failed') {
    const { kind, source } = attrs(), video = kind === 'video'
    release()
    frame.style.aspectRatio = '16 / 9'; frame.dataset.state = reason
    const message = element('span')
    message.textContent = reason === 'missing' ? (video ? labels.videoNotFound(source) : labels.imageNotFound(source)) : (video ? labels.couldNotLoadVideo(source) : labels.couldNotLoadImage(source))
    frame.replaceChildren(element('span', 'visual-media-missing'))
    frame.firstElementChild!.append(icon('i-carbon-image'), message)
  }
  function loaded() { frame.style.aspectRatio = ''; frame.dataset.state = 'loaded' }
  function picture(url: string, current: () => boolean) {
    if (attrs().kind === 'video') {
      const video = element('video'); video.preload = 'metadata'; video.muted = true; video.defaultMuted = true
      video.controls = false; video.autoplay = false; video.hidden = true; video.tabIndex = -1
      video.setAttribute('referrerpolicy', 'no-referrer')
      video.addEventListener('loadedmetadata', () => { if (current()) { video.hidden = false; loaded() } })
      video.addEventListener('error', () => { if (current()) unavailable('failed') })
      video.src = url
      frame.append(video, element('span', 'visual-media-play'))
      frame.lastElementChild!.append(icon('i-carbon-play-filled-alt'))
      return
    }
    const image = element('img'); image.alt = attrs().alt; image.draggable = false; image.hidden = true; image.referrerPolicy = 'no-referrer'
    image.addEventListener('load', () => { if (current()) { image.hidden = false; loaded() } })
    image.addEventListener('error', () => { if (current()) unavailable('failed') })
    image.src = url
    frame.append(image)
  }
  function youtube(current: () => boolean, signal: AbortSignal) {
    const source = attrs().source, title = element('div', 'visual-youtube-title'), play = element('span', 'visual-youtube-play'), name = element('span', 'visual-youtube-name')
    const label = (text: string) => { title.textContent = text; frame.setAttribute('aria-label', labels.youtubeVideo(text)) }
    frame.classList.add('visual-youtube'); frame.setAttribute('role', 'img'); frame.dataset.state = 'loaded'
    play.append(icon('i-carbon-play-filled-alt')); name.textContent = labels.youtube
    frame.append(title, play, name); label(source)
    options.media.videoTitle?.(youtubeId(source), signal).then(found => { if (current() && typeof found === 'string' && found) label(found) }, () => {})
  }
  function draw() {
    controller?.abort(); controller = new AbortController()
    const signal = controller.signal, current = reset(signal), { kind, source } = attrs()
    if (kind === 'youtube') { youtube(current, signal); return }
    options.media.resolve(source, signal).then(url => { if (current()) { if (url) picture(url, current); else unavailable('missing') } }, () => { if (current()) unavailable('failed') })
  }
  function select(event: MouseEvent) {
    if (event.button !== 0) return
    event.preventDefault()
    const position = getPos()
    if (position === undefined) return
    view.dispatch(view.state.tr.setSelection(NodeSelection.create(view.state.doc, position)))
    view.focus()
  }
  dom.addEventListener('mousedown', select)
  // A click never reaches a video: there are no controls, and the default action is cancelled.
  dom.addEventListener('click', event => event.preventDefault())
  layout(); draw()
  return { dom,
    update(next) {
      if (next.type !== node.type) return false
      const previous = attrs(); node = next
      const { kind, call, source, alt } = attrs()
      layout()
      if (previous.kind !== kind || previous.call !== call || previous.source !== source) draw()
      else if (previous.alt !== alt) { const image = frame.querySelector('img'); if (image) image.alt = alt }
      return true
    },
    stopEvent: event => /^(mouse|click|dblclick|pointer|drag)/.test(event.type),
    ignoreMutation: (mutation: ViewMutationRecord) => mutation.type !== 'selection',
    destroy() { controller?.abort(); release() },
  }
}
