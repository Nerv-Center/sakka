// The writing view's upload placeholders and the drop line. They are widgets, never document content, so
// nothing here reaches the source. Retry and Remove carry `data-upload-action` and `data-upload-id`;
// the host listens for their clicks.
import { Plugin, PluginKey } from '@tiptap/pm/state'
import { Decoration, DecorationSet, type EditorProps, type EditorView } from '@tiptap/pm/view'
import type { MediaUploadError } from './editor-host'
import type { UploadSlot } from './media-uploads'
import type { VisualFrame, WritingViewLabels } from './tiptap-presentation'

/** Drags and drops over a widget reach the view, so a file dropped on one is taken; clicks and keys stay with its buttons. */
const stopEvent = (event: Event) => !event.type.startsWith('drag') && event.type !== 'drop'

/** The view position of the boundary before the first block starting at or after raw offset `at`, or the end of the document. */
function boundary(frame: VisualFrame, at: number): number {
  const block = frame.blocks.find(entry => frame.projection.nodes[entry.node]!.range.from >= at)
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

/** Why an upload failed, as the placeholder says it: the server's own message for an unexplained refusal. */
export function uploadReason(error: MediaUploadError | undefined, labels: WritingViewLabels): string {
  if (!error) return labels.uploadReason.server
  return error.code === 'server' && error.detail ? error.detail : labels.uploadReason[error.code]
}

function placeholder(slot: UploadSlot, labels: WritingViewLabels): HTMLElement {
  const name = slot.name ?? slot.file.name
  const dom = element('div', slot.status === 'failed' ? 'visual-upload visual-upload-failed' : 'visual-upload')
  dom.contentEditable = 'false'
  dom.dataset.uploadId = slot.id
  if (slot.status === 'failed') {
    dom.setAttribute('role', 'alert')
    const actions = element('div', 'visual-upload-actions')
    const retry = element('button', undefined, labels.uploadRetry), remove = element('button', undefined, labels.remove)
    for (const [button, action] of [[retry, 'retry'], [remove, 'remove']] as const) {
      button.type = 'button'; button.dataset.uploadAction = action; button.dataset.uploadId = slot.id
    }
    retry.prepend(icon('i-carbon-renew'))
    actions.append(retry, remove)
    dom.append(element('span', 'visual-upload-name', name), element('span', 'visual-upload-message', labels.uploadFailed(uploadReason(slot.error, labels))), actions)
    return dom
  }
  dom.setAttribute('role', 'status')
  const percent = slot.total > 0 ? Math.round(slot.loaded / slot.total * 100) : 0
  const progress = element('progress')
  progress.max = 100; progress.value = percent; progress.setAttribute('aria-label', name)
  const row = element('div', 'visual-upload-progress')
  row.append(progress, element('span', undefined, `${percent}%`))
  dom.append(icon('i-carbon-image'), element('span', 'visual-upload-name', name), row)
  return dom
}

function dropLine(labels: WritingViewLabels): HTMLElement {
  const dom = element('div', 'visual-drop-line')
  dom.contentEditable = 'false'
  dom.append(element('span', undefined, labels.dropToUpload))
  return dom
}

/**
 * A widget for the drop line, when `dropAt` is set, and one per slot, each at the boundary before the block
 * its raw offset goes before. At one boundary the drop line comes first, then the slots in queue order.
 */
export function uploadDecorations(frame: VisualFrame, slots: readonly UploadSlot[], dropAt: number | undefined, labels: WritingViewLabels): DecorationSet {
  if (!slots.length && dropAt === undefined) return DecorationSet.empty
  const widgets: Decoration[] = []
  if (dropAt !== undefined) widgets.push(Decoration.widget(boundary(frame, dropAt), () => dropLine(labels), { side: -1, ignoreSelection: true, key: 'drop-line', stopEvent }))
  for (const slot of slots) {
    const percent = slot.total > 0 ? Math.round(slot.loaded / slot.total * 100) : 0
    const reason = slot.status === 'failed' ? uploadReason(slot.error, labels) : ''
    widgets.push(Decoration.widget(boundary(frame, slot.at), () => placeholder(slot, labels),
      { side: -1, ignoreSelection: true, key: `${slot.id}:${slot.status}:${percent}:${reason}:${slot.name ?? slot.file.name}`, stopEvent, slot: slot.id }))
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

/** What the placeholders show: the installed frame, whether it is at the source's revision, the slots and the drop point. */
export type UploadView = { frame: VisualFrame; current: boolean; slots: readonly UploadSlot[]; dropAt: number | undefined }
export const uploadPluginKey = new PluginKey<DecorationSet>('uploads')

/**
 * Draws the placeholders and the drop line. Dispatch a transaction with `uploadPluginKey` meta to redraw.
 * Offsets are placed only in a frame at the source's revision that the view shows; while the view is behind
 * the source or a composition changes it, the widgets already shown follow the view's own changes, and the
 * ones whose slot is gone are removed.
 */
export function uploadPlugin(view: () => UploadView | undefined, labels: WritingViewLabels, handleDOMEvents: NonNullable<EditorProps['handleDOMEvents']>): Plugin<DecorationSet> {
  return new Plugin<DecorationSet>({ key: uploadPluginKey,
    state: {
      init: () => DecorationSet.empty,
      apply(transaction, shown, _before, state) {
        const next = view()
        if (!next || (!next.slots.length && next.dropAt === undefined)) return DecorationSet.empty
        if (next.current && state.doc.eq(next.frame.doc)) return uploadDecorations(next.frame, next.slots, next.dropAt, labels)
        const ids = new Set(next.slots.map(slot => slot.id)), mapped = shown.map(transaction.mapping, transaction.doc)
        return mapped.remove(mapped.find(undefined, undefined, spec => spec.slot === undefined ? next.dropAt === undefined : !ids.has(spec.slot as string)))
      },
    },
    props: { decorations: state => uploadPluginKey.getState(state), handleDOMEvents },
  })
}
