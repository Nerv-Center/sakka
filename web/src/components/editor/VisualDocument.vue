<script setup lang="ts">
import { useWritingEditorI18n } from '../../composables/useWritingEditorI18n'
import { writingViewLabels } from '../../composables/writing-view-labels'
import { onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { Editor, EditorContent } from '@tiptap/vue-3'
import { NodeSelection } from '@tiptap/pm/state'
import { attachVisualEditor, type VisualCommand, type VisualEditorAdapter } from '../../editor/visual/tiptap-adapter'
import { holdsText } from '../../editor/visual/tiptap-range'
import { visualExtensions, type PreviewState, type SourceLocator } from '../../editor/visual/tiptap-presentation'
import type { EditRejected, RawSelection, SourceSession } from '../../editor/visual/document-types'
import type { TableRefreshState, TableViewAction } from '../../editor/visual/tiptap-table-view'
import type { ParsedTable } from '../../editor/visual/clipboard'
import type { EditorMediaOperations, MediaSelection, PasteMode } from '../../editor/visual/editor-host'
import type { ByteRange, Projection, TableCommand, ImportProvenance } from '../../editor/visual/types'
import type { MediaInsert } from '../../editor/visual/media-insert'
import type { MediaChange } from '../../editor/visual/media-edit'
import type { SourceCommand } from '../../editor/visual/source-commands'
import type { Discarded } from '../../editor/visual/held-input'
import { createUploadQueue, uploadableFiles, uploadNames, type UploadQueue, type UploadSlot } from '../../editor/visual/media-uploads'
import { dropBoundary, uploadPlugin, uploadPluginKey, type UploadView } from '../../editor/visual/tiptap-upload-view'
import type { EditorView } from '@tiptap/pm/view'

const props = withDefaults(defineProps<{ session: SourceSession; projection: Projection; preview: PreviewState; media: EditorMediaOperations; refreshStates?: Record<string, TableRefreshState>; pasteMode?: PasteMode
  /** The caret of the editor the writer sees, which an upload landing in the background keeps; this view's own when it gives none. */
  writerSelection?: () => RawSelection | undefined }>(), { pasteMode: 'formatted', writerSelection: undefined })
const emit = defineEmits<{ requestSource: [range: ByteRange]; editRejected: [error: EditRejected]; requestRefresh: [bindingId: string]; requestTableSource: [bindingId: string]
  mediaSelection: [value: MediaSelection | undefined]; notice: [message: string]
  /** The style of the block holding the caret: 'paragraph', 'h1' to 'h3', or '' for any other selection. */
  blockStyle: [style: string]
  /** Whether text is selected, which Bold and Italic need. */
  textSelected: [selected: boolean]
  /** How many dropped, pasted or chosen files are still uploading; leaving the page stops them. */
  pendingUploads: [count: number]
  /** Whether input sent while the view waits for a parse is held. */
  held: [held: boolean]
  /** Held input dropped unapplied because the parse that arrived cannot be edited here. */
  discarded: [discarded: Discarded] }>()
const { t, locale } = useWritingEditorI18n()
const labels = writingViewLabels(t, () => locale.value)
const editor = shallowRef<Editor>(), composing = ref(false)
let bridge: VisualEditorAdapter | undefined
// Dropped and pasted files: the queue that uploads them, its placeholders, and the drop line while files are dragged over the text.
let uploads: UploadQueue | undefined, slots: readonly UploadSlot[] = [], dropAt: number | undefined
// The attached session and its revision, to tell whether the installed frame can place the slots' offsets.
let attachedSession: SourceSession | undefined, revision = 0, unsubscribeRevision: (() => void) | undefined, redrawQueued = false
let dragFrame = 0, dragCoords: { left: number; top: number } | undefined
const refreshListeners = new Set<() => void>()
let mediaSelected: MediaSelection | undefined, styleShown: string | undefined, textShown = false
watch(() => props.refreshStates, () => { for (const listener of refreshListeners) listener() })

async function requestSource(locator: SourceLocator) {
  const attached = bridge
  await attached?.settled()
  if (!attached || attached !== bridge) return
  const range = attached.requestSource(locator.block, locator.inline)
  if (range) emit('requestSource', range)
}
async function tableAction(block: number, action: TableViewAction) {
  const attached = bridge
  await attached?.settled()
  if (!attached || attached !== bridge) return
  const selected = attached.tableSelection(block)
  if (!selected) return
  const table = selected.node.table
  if (action === 'editSource') { emit('requestSource', selected.node.range); return }
  if (action === 'source') { if (table.kind === 'synced') emit('requestTableSource', table.bindingId); return }
  if (action === 'refresh') { if (table.kind === 'synced') emit('requestRefresh', table.bindingId); return }
  let command: TableCommand
  if (action === 'row' || action === 'column') command = { kind: action, action: 'insert', index: (action === 'row' ? selected.row : selected.column) + 1 }
  else if (action === 'removeRow' || action === 'removeColumn') command = { kind: action === 'removeRow' ? 'row' : 'column', action: 'remove', index: action === 'removeRow' ? selected.row : selected.column }
  else if (action === 'header') command = { kind: 'header', enabled: !table.header }
  else if (action === 'delete') command = { kind: 'delete' }
  else command = { kind: 'style', preset: action }
  if (attached.table(command, block) && command.kind !== 'style') editor.value?.view.focus()
}
/**
 * Reports the selected `#media` image block, its element and its controls as the installed view reads them,
 * or undefined for any other selection. A change to the document while the image stays selected reports it
 * again, so the controls read its new arguments.
 */
function reportMediaSelection(docChanged: boolean) {
  const view = editor.value?.view, selected = view?.state.selection
  let next: MediaSelection | undefined
  if (selected instanceof NodeSelection && selected.node.type.name === 'sourceMedia' && selected.node.attrs.call === 'media' && selected.node.attrs.kind === 'image') {
    const element = view!.nodeDOM(selected.from), block = Number(selected.node.attrs.block), state = bridge?.mediaState(block)
    if (element instanceof HTMLElement && state) next = { block, element, state }
  }
  // Fit and scaling are not drawn, so a parse can change the controls without changing the document.
  const same = next?.block === mediaSelected?.block && next?.element === mediaSelected?.element && JSON.stringify(next?.state) === JSON.stringify(mediaSelected?.state)
  if (same && !(next && docChanged)) return
  mediaSelected = next
  emit('mediaSelection', next)
}
function reportBlockStyle() {
  const selected = editor.value?.state.selection
  let style = ''
  if (selected && !(selected instanceof NodeSelection)) {
    const block = selected.$from.parent
    style = block.type.name === 'heading' ? `h${block.attrs.level}` : block.type.name === 'paragraph' ? 'paragraph' : ''
  }
  if (style === styleShown) return
  styleShown = style
  emit('blockStyle', style)
}
function reportTextSelected() {
  const state = editor.value?.state
  const selected = !!state && holdsText(state.doc, state.selection.from, state.selection.to)
  if (selected === textShown) return
  textShown = selected
  emit('textSelected', selected)
}
/** Redraws the placeholders and the drop line; they are decorations, so the document does not change. */
function redraw() {
  // After the current dispatch: a slot moves inside the session's own change, which can be the view's typing.
  if (redrawQueued) return
  redrawQueued = true
  queueMicrotask(() => {
    redrawQueued = false
    const view = editor.value?.view
    if (view && !view.isDestroyed) view.dispatch(view.state.tr.setMeta(uploadPluginKey, true))
  })
}
/** Uploads the images and videos among `files` to raw offset `at`, and names the rest in a notice. Whether any was added. */
function addFiles(files: File[], at: number, source: 'drop' | 'paste', html?: string): boolean {
  const { accepted, skipped } = uploadableFiles(files)
  if (skipped.length) emit('notice', labels.notAdded(skipped.map(file => file.name).join(', ')))
  if (accepted.length) uploads?.add(accepted, at, uploadNames(accepted, html, source))
  return accepted.length > 0
}
/**
 * Adds a file chosen outside the text to the upload queue after the block holding the caret, with the name it
 * has as a drop. Whether it was added: false when no block holds the caret, which is reported as an edit that
 * needs Typst, or when the file is neither an image nor a video, which a notice names.
 */
function uploadAfterCaret(file: File): boolean {
  const at = bridge?.afterCaret()
  return at !== undefined && addFiles([file], at, 'drop')
}
function clearDrop() {
  if (dragFrame) cancelAnimationFrame(dragFrame)
  dragFrame = 0; dragCoords = undefined
  if (dropAt !== undefined) { dropAt = undefined; redraw() }
}
const hasFiles = (event: DragEvent) => !!event.dataTransfer && Array.from(event.dataTransfer.types).includes('Files')
// A file drag shows the drop line only. `prosemirror-dropcursor` listens on `view.dom` itself, after ProseMirror's own
// listener that runs these handlers, so stopping the event here keeps the text drop cursor away.
const fileDrags = {
  dragover(view: EditorView, event: DragEvent) {
    if (!hasFiles(event)) return false
    event.preventDefault(); event.stopImmediatePropagation()
    event.dataTransfer!.dropEffect = 'copy'
    dragCoords = { left: event.clientX, top: event.clientY }
    if (!dragFrame) dragFrame = requestAnimationFrame(() => {
      dragFrame = 0
      if (!bridge || !dragCoords || view.isDestroyed) return
      const next = dropBoundary(view, bridge.frame, dragCoords)
      if (next !== dropAt) { dropAt = next; redraw() }
    })
    return true
  },
  dragleave(view: EditorView, event: DragEvent) {
    if (!(event.relatedTarget instanceof Node && view.dom.contains(event.relatedTarget))) clearDrop()
    return false
  },
  drop(view: EditorView, event: DragEvent) {
    const files = Array.from(event.dataTransfer?.files ?? [])
    if (!files.length) return false
    event.preventDefault(); event.stopImmediatePropagation()
    // The boundary is read from the document the view shows, which can be behind the body until a parse arrives.
    const at = bridge ? bridge.rawFromFrame(dropBoundary(view, bridge.frame, { left: event.clientX, top: event.clientY })) : undefined
    clearDrop()
    if (at !== undefined) addFiles(files, at, 'drop')
    return true
  },
}
/** Retry and Remove on a failed placeholder; the view leaves their clicks alone. */
function uploadAction(event: MouseEvent) {
  const button = event.target instanceof Element ? event.target.closest<HTMLElement>('[data-upload-action]') : null
  const id = button?.dataset.uploadId
  if (!button || !id) return
  if (button.dataset.uploadAction === 'retry') uploads?.retry(id)
  else uploads?.remove(id)
}
/** What the placeholders show; the body is read only when one is drawn. */
function uploadView(): UploadView | undefined {
  const attached = bridge, session = attachedSession
  if (!attached || !session) return undefined
  return { frame: attached.frame, body: () => session.snapshot().document.body, current: attached.frame.projection.revision === revision, slots, dropAt }
}
let reportedUploads = 0
function reportUploads(count: number) { if (count !== reportedUploads) { reportedUploads = count; emit('pendingUploads', count) } }
function attach() {
  bridge?.destroy()
  uploads?.dispose(); unsubscribeRevision?.(); slots = []; dropAt = undefined; reportUploads(0)
  composing.value = false
  if (!editor.value) return
  const session = props.session, projection = props.projection
  const attached = attachVisualEditor(editor.value, session, () => props.session === session ? props.projection : projection, {
    onRejected: error => emit('editRejected', error),
    onCompositionChange: active => { composing.value = active },
    onHeldChange: held => emit('held', held),
    onDiscarded: discarded => emit('discarded', discarded),
    pasteMode: () => props.pasteMode,
    onPasteFiles: (files, at, html) => addFiles(files, at, 'paste', html),
  })
  bridge = attached; attachedSession = session
  revision = session.snapshot().revision
  unsubscribeRevision = session.subscribe(change => { revision = change.revision })
  uploads = createUploadQueue({ session, get media() { return props.media }, current: () => attached.current(),
    insert: (item, at) => attached.insertMediaBefore(item, at, props.writerSelection?.()), onChange: next => { slots = next; reportUploads(next.filter(slot => slot.status === 'uploading').length); redraw() },
    onNotInserted: name => emit('notice', labels.notInserted(name)) })
  redraw()
}
onMounted(() => {
  // The adapter turns editing off until the post can be edited here; the text box then says it is read-only.
  // ProseMirror computes the attributes again on every state update and every setEditable. Tiptap builds the
  // view inside its constructor, before `editor.value` holds the editor, so until then they use the option
  // the editor starts with.
  const startsEditable = true
  const readOnly = () => !(editor.value ? editor.value.isEditable : startsEditable)
  editor.value = new Editor({
    extensions: visualExtensions({ labels, requestSource, tableAction, refreshState: id => props.refreshStates?.[id], subscribeRefresh: listener => { refreshListeners.add(listener); return () => refreshListeners.delete(listener) },
      get media() { return props.media } }), content: '', injectCSS: false,
    enableInputRules: false, enablePasteRules: false, editable: startsEditable,
    editorProps: { attributes: () => ({ role: 'textbox', 'aria-label': t('editor.documentBody'), 'aria-multiline': 'true', spellcheck: 'true',
      ...(readOnly() ? { 'aria-readonly': 'true' } : {}) }) },
  })
  // A plugin, not editor props: the editor sets its props again whenever it turns editing on or off, which would
  // drop the adapter's own DOM handlers. It goes first so a file drag shows the drop line, not the drop cursor.
  editor.value.registerPlugin(uploadPlugin(uploadView, labels, fileDrags),
    (plugin, plugins) => [plugin, ...plugins])
  editor.value.on('transaction', ({ transaction }) => { reportMediaSelection(transaction.docChanged); reportBlockStyle(); reportTextSelected() })
  attach()
})
watch(() => props.session, async () => {
  const attached = bridge
  await attached?.settled()
  if (attached === bridge) attach()
})
watch(() => props.projection, () => { if (bridge?.updateProjection()) reportMediaSelection(false) })
onBeforeUnmount(() => {
  clearDrop(); uploads?.dispose(); uploads = undefined; unsubscribeRevision?.(); slots = []; reportUploads(0)
  bridge?.destroy(); bridge = undefined; editor.value?.destroy()
  mediaSelected = undefined; emit('mediaSelection', undefined)
})

function run(command: VisualCommand): boolean {
  const accepted = bridge?.run(command) ?? false
  if (accepted) editor.value?.view.focus()
  return accepted
}
async function link(href: string, text: string): Promise<boolean> {
  const accepted = await bridge?.link(href, text) ?? false
  if (accepted) editor.value?.view.focus()
  return accepted
}
defineExpose({ composing, run, link,
  selectedText: () => bridge?.selectedText() ?? '',
  tableCommand: (command: TableCommand, block?: number) => bridge?.table(command, block) ?? false,
  importTable: (input: ParsedTable, provenance?: ImportProvenance) => bridge?.importTable(input, provenance) ?? false,
  pasteTable: (input: ParsedTable) => bridge?.pasteTable(input) ?? false,
  insertMedia: (insert: MediaInsert) => bridge?.insertMedia(insert) ?? false,
  uploadAfterCaret,
  changeMedia: (block: number, change: MediaChange) => bridge?.changeMedia(block, change) ?? false,
  removeMedia: (block: number) => bridge?.removeMedia(block) ?? false,
  sourceCommand: (command: SourceCommand, selection: RawSelection) => bridge?.sourceCommand(command, selection) ?? false,
  mediaState: (block: number) => bridge?.mediaState(block),
  current: () => bridge?.current() ?? Promise.resolve(),
  flushed: () => bridge?.flushed() ?? Promise.resolve(),
  settled: () => bridge?.settled() ?? Promise.resolve(),
  selection: () => bridge?.selection(),
  restoreSelection: (selection: RawSelection) => bridge?.restoreSelection(selection) ?? false,
  undo: () => bridge?.undo() ?? false,
  redo: () => bridge?.redo() ?? false,
  focus: (at?: 'start') => { if (bridge) bridge.focus(at); else editor.value?.view.focus() },
})
</script>

<template>
  <section class="visual-document" :data-preview-status="preview.status" @click="uploadAction">
    <EditorContent :editor="editor" class="visual-body" />
  </section>
</template>

<style scoped>
.visual-document {
  box-sizing: border-box;
  width: 100%;
  max-width: 820px;
  min-width: 0;
  margin-inline: auto;
  padding: 0 56px 70px;
  background: var(--admin-bg);
  color: var(--admin-fg);
}
.visual-body { min-width: 0; }
.visual-body :deep(.tiptap) {
  min-height: 240px;
  font-family: ui-sans-serif, system-ui, sans-serif;
  font-size: 16px;
  line-height: 1.75;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
  outline: none;
}
.visual-body :deep(.tiptap:focus-visible) { outline: 2px solid var(--admin-accent); outline-offset: 8px; }
.visual-body :deep(p) { margin: 0 0 21px; }
.visual-body :deep(h1), .visual-body :deep(h2), .visual-body :deep(h3) {
  font-family: var(--admin-font-display);
  font-weight: 600;
  line-height: 1.35;
}
.visual-body :deep(h1) { margin: 32px 0 14px; font-size: 27px; }
.visual-body :deep(h2) { margin: 32px 0 14px; font-size: 23px; }
.visual-body :deep(h3) { margin: 26px 0 12px; font-size: 19px; }
.visual-body :deep(a) { color: var(--admin-accent); text-decoration: underline; text-underline-offset: 3px; }
.visual-body :deep(code) { padding: 1px 4px; border-radius: 3px; background: var(--admin-accent-soft); font-family: ui-monospace, monospace; font-size: 0.9em; }
.visual-body :deep(blockquote) { margin: 28px 0; padding-left: 20px; border-left: 3px solid var(--admin-accent); font-family: var(--admin-font-display); font-size: 19px; }
.visual-body :deep(ul), .visual-body :deep(ol) { margin: 0; padding-left: 26px; }
.visual-body :deep(li > p) { margin-bottom: 8px; }
.visual-body :deep(hr) { margin: 30px 0; border: 0; border-top: 1px solid var(--admin-border); }
.visual-body :deep(.visual-opaque-block), .visual-body :deep(.visual-opaque-inline) {
  background: var(--admin-accent-soft);
  border: 1px solid var(--admin-border);
  border-radius: 5px;
  color: var(--admin-muted);
  font: 13px/1.4 ui-sans-serif, system-ui, sans-serif;
  white-space: normal;
}
.visual-body :deep(.visual-opaque-block) { display: flex; align-items: center; justify-content: space-between; gap: 16px; margin: 20px 0; padding: 8px 12px; }
.visual-body :deep(.visual-opaque-inline) { display: inline-flex; max-width: 100%; align-items: baseline; gap: 8px; padding: 0 8px; vertical-align: baseline; }
.visual-body :deep(.visual-opaque-block button), .visual-body :deep(.visual-opaque-inline button) {
  flex-shrink: 0;
  min-height: 36px;
  padding: 6px;
  border: 0;
  border-radius: 3px;
  background: transparent;
  color: var(--admin-accent);
  font: inherit;
  text-decoration: underline;
  text-underline-offset: 3px;
  cursor: pointer;
}
.visual-body :deep(button:focus-visible) { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.visual-body :deep(.ProseMirror-selectednode) { outline: 2px solid var(--admin-accent); }

.visual-body :deep(.visual-table) { margin: 28px 0; min-width: 0; font-size: 14px; line-height: 1.5; white-space: normal; }
.visual-body :deep(.visual-table-head), .visual-body :deep(.visual-table-actions), .visual-body :deep(.visual-table-foot) { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
.visual-body :deep(.visual-table-head) { margin-bottom: 8px; color: var(--admin-muted); font-size: 12px; }
.visual-body :deep(.visual-table-actions) { justify-content: flex-end; }
.visual-body :deep(.visual-table button), .visual-body :deep(.visual-table select) { min-height: 32px; padding: 4px 8px; border: 1px solid var(--admin-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; font-size: 12px; cursor: pointer; }
.visual-body :deep(.visual-table button:disabled), .visual-body :deep(.visual-table select:disabled) { opacity: .55; cursor: default; }
.visual-body :deep(.visual-table-head button) { border-color: transparent; background: transparent; }
.visual-body :deep(.visual-table-tools) { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-bottom: 9px; padding: 6px; border: 1px solid var(--admin-border); border-radius: 4px; background: var(--admin-surface); }
.visual-body :deep(.visual-table-tools > button) { display: inline-flex; align-items: center; gap: 4px; }
.visual-body :deep(.visual-table-tools[hidden]), .visual-body :deep(.visual-table-menu[hidden]), .visual-body :deep(.visual-table-error[hidden]) { display: none; }
.visual-body :deep(.visual-table-tools label) { display: flex; align-items: center; gap: 5px; margin-left: auto; color: var(--admin-muted); font-size: 12px; }
.visual-body :deep(.visual-table-more) { position: relative; }
.visual-body :deep(.visual-table-menu) { position: absolute; z-index: 4; top: calc(100% + 4px); left: 0; min-width: 160px; padding: 5px; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-bg); box-shadow: 0 8px 24px #0002; }
.visual-body :deep(.visual-table-menu button) { display: block; width: 100%; border: 0; text-align: left; }
.visual-body :deep(.visual-table-scroller) { overflow: auto; max-width: 100%; border-block: 1px solid var(--admin-border); scrollbar-width: thin; }
.visual-body :deep(.visual-data-table) { width: 100%; table-layout: fixed; border-collapse: collapse; --table-align: left; --table-inset: 11px 12px; --table-fill: transparent; --table-stroke: 1px solid var(--admin-border); }
.visual-body :deep(.visual-data-table td), .visual-body :deep(.visual-data-table th) { position: relative; min-width: 100px; padding: var(--table-inset); border: var(--table-stroke); text-align: var(--table-align); vertical-align: top; font-weight: 400; background: var(--table-fill); white-space: pre-wrap; overflow-wrap: anywhere; }
.visual-body :deep(.visual-data-table th) { font-weight: 600; background: var(--admin-accent-soft); }
.visual-body :deep(.visual-data-table p) { min-height: 22px; margin: 0; }
.visual-body :deep(.visual-data-table[data-style='striped'] tr:nth-child(even) td) { background: var(--admin-accent-soft); }
.visual-body :deep(.visual-data-table .selectedCell::after) { position: absolute; inset: 0; pointer-events: none; content: ''; background: var(--admin-accent-soft); outline: 2px solid var(--admin-accent); outline-offset: -2px; }
.visual-body :deep(.visual-table-foot) { margin-top: 8px; color: var(--admin-muted); font-size: 11px; }
.visual-body :deep(.visual-table-error) { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin: 10px 0 0; color: var(--admin-danger-text); font-size: 13px; }

.visual-body :deep(.visual-media) { margin: 28px 0; white-space: normal; cursor: default; }
.visual-body :deep(.visual-media-frame) { position: relative; box-sizing: border-box; max-width: 100%; border-radius: 3px; overflow: hidden; background: var(--admin-accent-soft); }
.visual-body :deep(.visual-media-frame[data-state='loaded']) { background: transparent; }
.visual-body :deep(.visual-media-frame img), .visual-body :deep(.visual-media-frame video) { display: block; width: 100%; height: auto; }
.visual-body :deep(.visual-media-frame [hidden]) { display: none; }
.visual-body :deep(.visual-media-missing) { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; gap: 8px; padding: 12px; color: var(--admin-muted); font: 13px/1.4 ui-sans-serif, system-ui, sans-serif; text-align: center; overflow-wrap: anywhere; }
.visual-body :deep(.visual-media-missing .i-carbon-image) { flex-shrink: 0; font-size: 20px; }
.visual-body :deep(.visual-media-play) { position: absolute; top: 50%; left: 50%; display: grid; width: 56px; height: 56px; margin: -28px 0 0 -28px; place-items: center; border-radius: 50%; background: #000a; color: #fff; font-size: 26px; pointer-events: none; }
.visual-body :deep(.visual-media figcaption) { margin-top: 10px; color: var(--admin-muted); font: 13px/1.5 ui-sans-serif, system-ui, sans-serif; text-align: center; }
.visual-body :deep(.visual-youtube) { background: linear-gradient(160deg, #1d2633, #0b0f15); color: #fff; }
.visual-body :deep(.visual-youtube-title) { position: absolute; top: 0; right: 0; left: 0; padding: 14px 16px 26px; background: linear-gradient(#000a, #0000); font: 500 15px/1.4 ui-sans-serif, system-ui, sans-serif; overflow-wrap: anywhere; }
.visual-body :deep(.visual-youtube-play) { position: absolute; top: 50%; left: 50%; display: grid; width: 68px; height: 48px; margin: -24px 0 0 -34px; place-items: center; border-radius: 12px; background: #c4302b; font-size: 22px; }
.visual-body :deep(.visual-youtube-name) { position: absolute; bottom: 12px; left: 16px; color: #ffffffc0; font: 12px/1.4 ui-sans-serif, system-ui, sans-serif; }

.visual-body :deep(.visual-drop-line) { position: relative; height: 2px; margin: 4px 0 25px; background: var(--admin-accent); pointer-events: none; }
.visual-body :deep(.visual-drop-line::before), .visual-body :deep(.visual-drop-line::after) { position: absolute; top: -3px; width: 8px; height: 8px; border-radius: 50%; background: var(--admin-accent); content: ''; }
.visual-body :deep(.visual-drop-line::before) { left: -4px; }
.visual-body :deep(.visual-drop-line::after) { right: -4px; }
.visual-body :deep(.visual-drop-line span) { position: absolute; top: -11px; left: 16px; padding: 2px 9px; border-radius: 999px; background: var(--admin-accent); color: var(--admin-accent-fg); font: 500 11px/1.5 ui-sans-serif, system-ui, sans-serif; white-space: nowrap; }
.visual-body :deep(.visual-upload) {
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  aspect-ratio: 16 / 7;
  margin: 24px 0;
  padding: 20px;
  border: 1px dashed var(--admin-control-border);
  border-radius: 5px;
  background: var(--admin-accent-soft);
  color: var(--admin-muted);
  font: 13px/1.5 ui-sans-serif, system-ui, sans-serif;
  text-align: center;
  white-space: normal;
  overflow-wrap: anywhere;
}
.visual-body :deep(.visual-upload .i-carbon-image), .visual-body :deep(.visual-upload .i-carbon-video) { width: 26px; height: 26px; }
.visual-body :deep(.visual-upload-name) { color: var(--admin-fg); font-weight: 500; }
.visual-body :deep(.visual-upload-progress) { display: flex; align-items: center; gap: 10px; width: min(320px, 100%); }
.visual-body :deep(.visual-upload-progress progress) { flex: 1; height: 6px; border: 0; border-radius: 3px; background: var(--admin-border); overflow: hidden; appearance: none; }
.visual-body :deep(.visual-upload-progress progress::-webkit-progress-bar) { background: var(--admin-border); }
.visual-body :deep(.visual-upload-progress progress::-webkit-progress-value) { background: var(--admin-accent); }
.visual-body :deep(.visual-upload-progress progress::-moz-progress-bar) { background: var(--admin-accent); }
.visual-body :deep(.visual-upload-failed) { border-color: var(--admin-danger); background: color-mix(in srgb, var(--admin-danger) 8%, transparent); }
.visual-body :deep(.visual-upload-message) { color: var(--admin-danger-text); }
.visual-body :deep(.visual-upload-actions) { display: flex; gap: 8px; }
.visual-body :deep(.visual-upload-actions button) { display: inline-flex; align-items: center; gap: 8px; min-height: 32px; padding: 4px 11px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; font-size: 12px; cursor: pointer; }

@media (max-width: 700px) {
  .visual-body :deep(.visual-table-head), .visual-body :deep(.visual-table-foot) { flex-wrap: wrap; }
  .visual-body :deep(.visual-table button), .visual-body :deep(.visual-table select) { min-height: 44px; }
  .visual-body :deep(.visual-table-tools label) { margin-left: 0; }
  .visual-document { padding: 0 20px 55px; }
  .visual-body :deep(.visual-opaque-block button), .visual-body :deep(.visual-opaque-inline button) { min-height: 44px; }
  .visual-body :deep(.visual-upload-actions button) { min-height: 44px; }
}
</style>
