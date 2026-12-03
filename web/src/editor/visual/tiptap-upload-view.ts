// The writing view's upload placeholders and the drop line. They are widgets, never document content, so
// nothing here reaches the source. Retry and Remove carry `data-upload-action` and `data-upload-id`;
// the host listens for their clicks.
import { Plugin, PluginKey } from '@tiptap/pm/state'
import { Decoration, DecorationSet, type EditorProps, type EditorView } from '@tiptap/pm/view'
import { serverDetailReason, type MediaUploadError } from './editor-host'
import { insertionBlock, type UploadSlot } from './media-uploads'
import { rawBytes } from './raw-text'
import { isFileDrag } from './file-drag'
import { VIDEO_EXTENSIONS } from '../../utils/media-extensions'
import type { VisualFrame, WritingViewLabels } from './tiptap-presentation'

/** A file dragged over a widget reaches the view, so a file dropped on one is taken; every other event stays with the widget. */
const stopEvent = (event: Event) => !isFileDrag(event)

/**
 * The view position where a file at raw offset `at` lands: before the block it goes before, or at the end of the
 * body, which is before a trailing empty paragraph when there is one, since the picture is added above it.
 */
function boundary(frame: VisualFrame, raw: Uint8Array, at: number): number {
  const index = insertionBlock(frame.projection, raw, at), end = frame.projection.byteLength
  const block = index < frame.projection.nodes.length ? frame.blocks.find(entry => entry.node >= index)
    : frame.blocks.find(entry => entry.source.from === entry.source.to && entry.source.from >= end)
  return block ? block.from : frame.doc.content.size
}

function element<K extends keyof HTMLElementTagNameMap>(tag: K, className?: string, text?: string): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag)
  if (className) node.className = className
  if (text !== undefined) node.textContent = text
  return node
}
function icon(name: string): HTMLElement {
  const node = element('span', `visual-upload-icon ${name}`)
  node.setAttribute('aria-hidden', 'true')
  return node
}

/** The placeholder's message: a limit refusal as the server wrote it, else the failure with its reason. */
export function uploadFailure(error: MediaUploadError | undefined, labels: WritingViewLabels): string {
  return error?.code === 'over_limit' && error.detail ? error.detail : labels.uploadFailed(uploadReason(error, labels))
}

/** Why an upload failed, as the placeholder says it: the server's own message for an unexplained refusal. */
export function uploadReason(error: MediaUploadError | undefined, labels: WritingViewLabels): string {
  if (!error) return labels.uploadReason.server
  return error.code === 'server' && error.detail ? serverDetailReason(error.detail) : labels.uploadReason[error.code]
}

const isVideo = (name: string) => VIDEO_EXTENSIONS.some(extension => name.toLowerCase().endsWith(extension))

/** A placeholder's element and how to show a new state of the same slot in it. */
export type Placeholder = { status: UploadSlot['status']; dom: HTMLElement; update(slot: UploadSlot): void }

function placeholder(slot: UploadSlot, labels: WritingViewLabels): Placeholder {
  const name = slot.name ?? slot.file.name
  const dom = element('div', slot.status === 'failed' ? 'visual-upload visual-upload-failed' : 'visual-upload')
  dom.contentEditable = 'false'
  dom.dataset.uploadId = slot.id
  if (slot.status === 'failed') {
    dom.setAttribute('role', 'alert')
    const actions = element('div', 'visual-upload-actions'), message = element('span', 'visual-upload-message')
    const retry = element('button', undefined, labels.uploadRetry), remove = element('button', undefined, labels.remove)
    for (const [button, action] of [[retry, 'retry'], [remove, 'remove']] as const) {
      button.type = 'button'; button.dataset.uploadAction = action; button.dataset.uploadId = slot.id
    }
    retry.prepend(icon('i-carbon-renew'))
    actions.append(retry, remove)
    dom.append(element('span', 'visual-upload-name', name), message, actions)
    const update = (next: UploadSlot) => { const text = uploadFailure(next.error, labels); if (message.textContent !== text) message.textContent = text }
    update(slot)
    return { status: slot.status, dom, update }
  }
  dom.setAttribute('role', 'status')
  const progress = element('progress'), amount = element('span')
  progress.max = 100; progress.setAttribute('aria-label', name)
  const row = element('div', 'visual-upload-progress')
  row.append(progress, amount)
  dom.append(icon(isVideo(slot.file.name) ? 'i-carbon-video' : 'i-carbon-image'), element('span', 'visual-upload-name', name), row)
  const update = (next: UploadSlot) => {
    const fraction = next.total > 0 ? Math.min(1, next.loaded / next.total) : 0
    const value = Math.round(fraction * 100), text = labels.percent(fraction)
    if (progress.value !== value) progress.value = value
    if (amount.textContent !== text) amount.textContent = text
  }
  update(slot)
  return { status: slot.status, dom, update }
}

function dropLine(labels: WritingViewLabels): HTMLElement {
  const dom = element('div', 'visual-drop-line')
  dom.contentEditable = 'false'
  dom.append(element('span', undefined, labels.dropToUpload))
  return dom
}

/** What the placeholders are drawn from: a frame, the body it shows, the slots and the drop point. */
export type UploadScene = { frame: VisualFrame; body: string; slots: readonly UploadSlot[]; dropAt: number | undefined }

/**
 * A widget for the drop line, when `dropAt` is set, and one per slot, each at the boundary before the block
 * its raw offset goes before. At one boundary the drop line comes first, then the slots in queue order.
 * A slot's widget stays while its status does: `placeholders` keeps their elements, and the caller shows a new
 * state of a slot, such as its progress, with `update` on the element already drawn.
 */
export function uploadDecorations(scene: UploadScene, labels: WritingViewLabels, placeholders = new Map<string, Placeholder>()): DecorationSet {
  const { frame, slots, dropAt } = scene
  for (const id of [...placeholders.keys()]) if (!slots.some(slot => slot.id === id)) placeholders.delete(id)
  if (!slots.length && dropAt === undefined) return DecorationSet.empty
  const raw = rawBytes(scene.body), widgets: Decoration[] = []
  if (dropAt !== undefined) widgets.push(Decoration.widget(boundary(frame, raw, dropAt), () => dropLine(labels), { side: -1, ignoreSelection: true, key: 'drop-line', stopEvent }))
  for (const slot of slots) {
    let shown = placeholders.get(slot.id)
    if (shown?.status !== slot.status) placeholders.set(slot.id, shown = placeholder(slot, labels))
    const dom = shown.dom
    widgets.push(Decoration.widget(boundary(frame, raw, slot.at), () => dom, { side: -1, ignoreSelection: true, key: `${slot.id}:${slot.status}`, stopEvent, slot: slot.id }))
  }
  return DecorationSet.create(frame.doc, widgets)
}

/**
 * The raw offset of the block boundary nearest a pointer: before the block under it when the pointer is in
 * its upper half, after it otherwise; before the first block above them all, and the end of the body below.
 */
export function dropBoundary(view: EditorView, frame: VisualFrame, coords: { left: number; top: number }): number {
  const blocks = frame.blocks, nodes = frame.projection.nodes, end = frame.projection.byteLength
  if (!blocks.length || frame.projection.byteLength === 0) return end
  const rect = (block: (typeof blocks)[number]) => { const dom = view.nodeDOM(block.from); return dom instanceof HTMLElement ? dom.getBoundingClientRect() : undefined }
  const hit = view.posAtCoords(coords)
  let index: number
  if (hit) {
    const at = hit.inside >= 0 ? hit.inside : hit.pos
    index = blocks.findIndex(block => at >= block.from && at < block.to)
    if (index < 0) index = blocks.findIndex(block => at <= block.from)
    if (index < 0) index = blocks.length - 1
  } else {
    const first = rect(blocks[0]!)
    if (!first || coords.top >= first.top) return end
    index = 0
  }
  const box = rect(blocks[index]!)
  if (!box || coords.top < box.top + box.height / 2) return nodes[blocks[index]!.node]!.range.from
  const next = blocks[index + 1]
  return next ? nodes[next.node]!.range.from : end
}

/**
 * What the placeholders show: the installed frame, whether it is at the source's revision, the slots and the drop
 * point. `body` is read only while a slot or the drop line is shown, since it copies the document.
 */
export type UploadView = Omit<UploadScene, 'body'> & { body(): string; current: boolean }
export const uploadPluginKey = new PluginKey<DecorationSet>('uploads')

/**
 * Draws the placeholders and the drop line. Dispatch a transaction with `uploadPluginKey` meta to redraw.
 * Offsets are placed only in a frame at the source's revision that the view shows; while the view is behind
 * the source or a composition changes it, the widgets already shown follow the view's own changes, and the
 * ones whose slot is gone are removed. The plugin view shows each slot's progress in its drawn element.
 */
export function uploadPlugin(view: () => UploadView | undefined, labels: WritingViewLabels, handleDOMEvents: NonNullable<EditorProps['handleDOMEvents']>): Plugin<DecorationSet> {
  const placeholders = new Map<string, Placeholder>()
  return new Plugin<DecorationSet>({ key: uploadPluginKey,
    state: {
      init: () => DecorationSet.empty,
      apply(transaction, shown, _before, state) {
        const next = view()
        if (!next || (!next.slots.length && next.dropAt === undefined)) { placeholders.clear(); return DecorationSet.empty }
        if (next.current && state.doc.eq(next.frame.doc)) return uploadDecorations({ frame: next.frame, body: next.body(), slots: next.slots, dropAt: next.dropAt }, labels, placeholders)
        const ids = new Set(next.slots.map(slot => slot.id)), mapped = shown.map(transaction.mapping, transaction.doc)
        return mapped.remove(mapped.find(undefined, undefined, spec => spec.slot === undefined ? next.dropAt === undefined : !ids.has(spec.slot as string)))
      },
    },
    props: { decorations: state => uploadPluginKey.getState(state), handleDOMEvents },
    view: () => ({ update() {
      for (const slot of view()?.slots ?? []) { const shown = placeholders.get(slot.id); if (shown?.status === slot.status) shown.update(slot) }
    } }),
  })
}
