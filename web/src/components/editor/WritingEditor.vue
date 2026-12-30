<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import { useWritingEditorI18n } from '../../composables/useWritingEditorI18n'
import { createDocumentProjection } from '../../composables/visual-post/projection'
import { insertSourceTable } from '../../composables/visual-post/source-table'
import type { LspConfig } from '../../composables/useCodemirror'
import { runSourceCommand, type SourceCommand } from '../../editor/visual/source-commands'
import { createCoordinates } from '../../editor/visual/source-coordinates'
import { encodeTableInput } from '../../editor/visual/table-content'
import type { MediaChange } from '../../editor/visual/media-edit'
import type { EditorMediaOperations, EditorPreview, MediaItem, MediaSelection, PasteMode } from '../../editor/visual/editor-host'
import type { ParsedTable } from '../../editor/visual/clipboard'
import type { ByteRange, ImportProvenance } from '../../editor/visual/types'
import type { EditRejected, RawSelection, SourceSession } from '../../editor/visual/document-types'
import type { TableRefreshState } from '../../editor/visual/tiptap-table-view'
import type { Discarded } from '../../editor/visual/held-input'
import VisualDocument from './VisualDocument.vue'
import ManagedSourceEditor from './ManagedSourceEditor.vue'
import ManagedWritingToolbar from './ManagedWritingToolbar.vue'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
import TableImportDialog from './TableImportDialog.vue'
import InsertImageDialog from './InsertImageDialog.vue'
import InsertVideoDialog from './InsertVideoDialog.vue'
import ImageControls from './ImageControls.vue'
import PreviewFrame from './PreviewFrame.vue'

const props = withDefaults(defineProps<{ session: SourceSession; preview: EditorPreview; media: EditorMediaOperations; lsp?: LspConfig; tableRefreshStates?: Record<string, TableRefreshState>; disabled?: boolean; pasteMode?: PasteMode }>(), { pasteMode: 'formatted' })
const emit = defineEmits<{ save: []; requestTableRefresh: [bindingId: string]; requestTableSource: [bindingId: string]; pendingUploads: [count: number]
  /** Whether input sent while the writing view waits for a parse is held. */
  held: [held: boolean] }>()
const { t } = useWritingEditorI18n()
const visual = ref<InstanceType<typeof VisualDocument>>(), source = ref<InstanceType<typeof ManagedSourceEditor>>()
const mode = ref<'visual' | 'source'>('visual'), modal = ref<null | 'table' | 'image' | 'replace' | 'video' | 'link' | 'preview' | 'discarded'>(null), notice = ref('')
const linkText = ref(''), linkUrl = ref('https://'), linkError = ref(''), tableError = ref(''), imageNames = ref<string[]>([])
const parser = createDocumentProjection(props.session)
let active = true, remembered: RawSelection = { anchor: 0, head: 0, affinity: 'after' }
let pendingVisualSelection: RawSelection | undefined
// The style of the block holding the caret in each view, for the paragraph style control.
const visualStyle = ref('paragraph'), sourceStyle = ref('paragraph')
// The Typst view writes empty marks at a caret, so its Bold and Italic need no selected text.
const visualText = ref(false)
const stopSession = props.session.subscribe(change => { remembered = change.selectionAfter })
/** The caret of the editor that is shown, if it has one. */
function shownSelection() { return mode.value === 'source' ? source.value?.selection() : visual.value?.selection() }
function selection() { return shownSelection() ?? remembered }
function remember() { remembered = selection() }
async function settled() { await Promise.all([source.value?.settled(), visual.value?.settled()]) }
/** Settled, and the input the writing view held while it waited for a parse is in the source. */
async function flushed() { await Promise.all([source.value?.settled(), visual.value?.flushed()]) }
function composing() { return !!source.value?.composing() || !!visual.value?.composing }
async function switchMode(next?: 'visual' | 'source', range?: ByteRange) {
  await settled(); if (!active) return
  // The caret is read from the writing view once it shows the source.
  if (mode.value === 'visual') { await visual.value?.current(); if (!active) return }
  remember(); props.session.closeHistoryGroup()
  if (range) remembered = { anchor: range.from, head: range.to, affinity: 'after' }
  mode.value = next ?? (mode.value === 'visual' ? 'source' : 'visual')
  await nextTick()
  if (mode.value === 'source') { source.value?.restoreSelection(remembered); source.value?.focus(); readSourceStyle() }
  else { pendingVisualSelection = remembered; restoreVisualSelection() }
}
function restoreVisualSelection() { if (mode.value === 'visual' && pendingVisualSelection && visual.value?.restoreSelection(pendingVisualSelection)) { pendingVisualSelection = undefined; visual.value?.focus() } }
watch(() => parser.projection.value, async () => { await nextTick(); restoreVisualSelection() })
// Input the writing view dropped unapplied, until Dismiss or a later notice; the result of copying its text.
const discarded = shallowRef<Discarded | null>(null), copied = ref<'copied' | 'failed'>()
function dropped(value: Discarded) { notice.value = ''; discarded.value = value }
watch(notice, message => { if (message) discarded.value = null })
function showDropped() { copied.value = undefined; modal.value = 'discarded' }
async function copyDropped() {
  try { await navigator.clipboard.writeText(discarded.value?.text ?? ''); copied.value = 'copied' } catch { copied.value = 'failed' }
}
function editRejected(error: EditRejected) { notice.value = error.code === 'limit' ? t('editor.limitExceeded') : t('editor.needsTypst') }
async function command(id: string) {
  if ((id === 'undo' || id === 'redo') && imageWait) imageWait.cancelled = true
  await settled(); if (!active) return
  const session = props.session; notice.value = ''
  if (id === 'undo' || id === 'redo') { if (mode.value === 'visual') visual.value?.[id](); else session[id](); return }
  if (id === 'table') { tableError.value = ''; modal.value = 'table'; return }
  if (id === 'image') { imageNames.value = postImages(); modal.value = 'image'; return }
  if (id === 'video') { modal.value = 'video'; return }
  if (id === 'link') {
    // The writing view shows the selected text as the writer reads it; the Typst view shows the selected source.
    if (mode.value === 'visual') linkText.value = visual.value?.selectedText() ?? ''
    else {
      const body = session.snapshot().document.body, coordinates = createCoordinates(body), a = coordinates.rawByteToUtf16(remembered.anchor), b = coordinates.rawByteToUtf16(remembered.head)
      linkText.value = typeof a === 'number' && typeof b === 'number' ? body.slice(Math.min(a, b), Math.max(a, b)) : ''
    }
    linkUrl.value = 'https://'; linkError.value = ''; modal.value = 'link'; return
  }
  if (mode.value === 'visual') {
    if (id === 'bold' || id === 'italic') { visual.value?.run({ kind: 'inlineMark', mark: id === 'bold' ? 'strong' : 'emphasis', action: 'toggle' }); return }
    if (['paragraph', 'h1', 'h2', 'h3'].includes(id)) { visual.value?.run({ kind: 'heading', level: id === 'paragraph' ? 0 : Number(id[1]) as 1 | 2 | 3 }); return }
    if (id === 'linebreak') { visual.value?.run({ kind: 'break' }); return }
  }
  if (id === 'paragraph') { sourceParagraph(); return }
  const sourceCommand: SourceCommand = id === 'linebreak' ? { kind: 'linebreak' } : { kind: 'snippet', id }
  // The writing view applies its commands itself, so they pass its guards; a refusal is reported by the view.
  // While it waits for a parse it holds the command behind the input sent before it.
  if (mode.value === 'visual') { visual.value?.sourceCommand(sourceCommand, remembered); return }
  const result = runSourceCommand(sourceCommand, remembered, session)
  if (result.kind === 'rejected') editRejected(result)
  else { remembered = result.selectionAfter; source.value?.focus() }
}
// The Typst view stays mounted and reports its caret on every change, also while the writing view is shown,
// so its style is read only while it is shown, from the caret's line alone.
function sourceSelection(selected: RawSelection) {
  remembered = selected
  if (mode.value === 'source') readSourceStyle()
}
function readSourceStyle() {
  const line = source.value?.caretLine()
  if (line === undefined) return
  const prefix = /^(={1,3}) /.exec(line)?.[1]
  sourceStyle.value = prefix ? `h${prefix.length}` : 'paragraph'
}
function sourceParagraph() {
  const session = props.session, snapshot = session.snapshot(), coordinates = createCoordinates(snapshot.document.body), selected = coordinates.rawByteToUtf16(remembered.head)
  if (typeof selected !== 'number') return
  let start = selected
  while (start > 0 && !['\n', '\r'].includes(snapshot.document.body[start - 1]!)) start--
  const prefix = snapshot.document.body.slice(start).match(/^={1,3} /)?.[0]
  if (!prefix) return
  const at = coordinates.rawUtf16ToByte(start)
  if (typeof at !== 'number') return
  const result = session.transact({ baseRevision: snapshot.revision, origin: 'toolbar', edits: [{ range: { from: at, to: at + prefix.length }, expected: prefix, insert: '' }], selection: remembered, historyGroup: `paragraph:${snapshot.revision}` })
  if (result.kind === 'rejected') editRejected(result)
}
async function insertLink() {
  const encoded = encodeTableInput({ header: false, rows: [[[ { kind: 'link', href: linkUrl.value, children: [{ kind: 'text', text: linkText.value }] } ]]] })
  if ('code' in encoded || !linkText.value) { linkError.value = t('link.invalid'); return }
  // In the writing view the link goes through its planners, so escapes, marks, paragraph breaks and pictures in the
  // selection are kept or the link is refused; a refusal is reported by the view.
  if (mode.value === 'visual') { if (await visual.value?.link(linkUrl.value, linkText.value) && active) modal.value = null; return }
  const session = props.session, snapshot = session.snapshot(), coordinates = createCoordinates(snapshot.document.body)
  const from = Math.min(remembered.anchor, remembered.head), to = Math.max(remembered.anchor, remembered.head), a = coordinates.rawByteToUtf16(from), b = coordinates.rawByteToUtf16(to)
  if (typeof a !== 'number' || typeof b !== 'number') return
  const insert = encoded.rows[0]![0]!.raw, end = from + new TextEncoder().encode(insert).length
  const result = session.transact({ baseRevision: snapshot.revision, origin: 'toolbar', edits: [{ range: { from, to }, expected: snapshot.document.body.slice(a, b), insert }], selection: remembered,
    selectionAfter: { anchor: end, head: end, affinity: 'after' }, historyGroup: `link:${snapshot.revision}` })
  if (result.kind === 'rejected') editRejected(result); else modal.value = null
}
function importTable(value: { input: ParsedTable; provenance?: ImportProvenance }) {
  const inserted = mode.value === 'visual' ? visual.value?.importTable(value.input, value.provenance)
    : insertSourceTable(props.session, remembered, value.input, value.provenance).kind === 'applied'
  if (inserted) modal.value = null
  else tableError.value = t('table.insertionError')
}
/** The distinct image sources the document's media blocks name. */
function postImages(): string[] {
  const names = parser.projection.value.nodes.flatMap(node => node.kind === 'editable' && node.role === 'media' && node.media?.kind === 'image' ? [node.media.source.value] : [])
  return [...new Set(names)]
}
async function insertImage(item: MediaItem) {
  modal.value = null
  await settled(); if (!active) return
  const described = { ...(item.alt ? { alt: item.alt } : {}), ...(item.caption ? { caption: item.caption } : {}) }
  if (visual.value?.insertMedia({ call: 'media', name: item.name, ...described })) visual.value?.focus()
}

async function insertVideo(value: { kind: 'youtube'; videoId: string } | { kind: 'file'; file: File }) {
  modal.value = null
  await settled(); if (!active) return
  const added = value.kind === 'file' ? visual.value?.uploadAfterCaret(value.file) : visual.value?.insertMedia({ call: 'youtube', videoId: value.videoId })
  if (added) visual.value?.focus()
}

// The selected picture, and whether its controls were closed while it stayed selected; the picture's and the scroll area's rects place the controls.
const selectedImage = shallowRef<MediaSelection>(), imageControlsClosed = ref(false), imageAnchor = shallowRef<DOMRect>(), imageBounds = shallowRef<DOMRect>()
const controls = ref<InstanceType<typeof ImageControls>>(), scroller = ref<HTMLElement>(), imageInView = ref(true)
// The picture is followed while its controls are open, also while it is scrolled out of view and they are hidden.
const imageTracked = computed(() => mode.value === 'visual' && !!selectedImage.value && !imageControlsClosed.value)
const imageControlsShown = computed(() => imageTracked.value && !!imageAnchor.value && !!imageBounds.value && imageInView.value)
let anchorFrame = 0, resizes: ResizeObserver | undefined
function measureImage() {
  anchorFrame = 0
  const anchor = selectedImage.value?.element.getBoundingClientRect(), view = scroller.value?.getBoundingClientRect()
  imageAnchor.value = anchor
  imageBounds.value = view
  imageInView.value = !anchor || !view || !(anchor.bottom < view.top || anchor.top > view.bottom || anchor.right < view.left || anchor.left > view.right)
}
function measureSoon() { if (!anchorFrame) anchorFrame = requestAnimationFrame(measureImage) }
/** Follows the picture: scrolling anywhere, resizing the window, the picture or the scroll area moves the controls. */
function trackImage(element: HTMLElement | undefined) {
  window.removeEventListener('scroll', measureSoon, true); window.removeEventListener('resize', measureSoon)
  resizes?.disconnect(); resizes = undefined
  if (anchorFrame) { cancelAnimationFrame(anchorFrame); anchorFrame = 0 }
  if (!element) return
  window.addEventListener('scroll', measureSoon, true); window.addEventListener('resize', measureSoon)
  if (typeof ResizeObserver !== 'undefined') {
    resizes = new ResizeObserver(measureSoon)
    resizes.observe(element)
    if (scroller.value) resizes.observe(scroller.value)
  }
  measureImage()
}
watch(() => imageTracked.value ? selectedImage.value?.element : undefined, trackImage, { flush: 'post' })
watch(notice, measureImage, { flush: 'post' })
function selectImage(value: MediaSelection | undefined) {
  // Closed controls come back when the selection moves to another picture, or leaves this one and returns.
  if (!value || value.block !== selectedImage.value?.block) imageControlsClosed.value = false
  selectedImage.value = value
  measureImage()
}

/**
 * Runs one change, Replace or Remove from the image controls once the writing view is current, on the
 * picture it was made for. It runs only when that picture is still selected after the wait and no Undo or
 * Redo came in between. Input that arrives while one waits is ignored, and the controls show the source
 * again afterwards.
 */
const imageBusy = ref(false)
// The action waiting for the view to catch up, cancelled by an Undo or Redo made meanwhile.
let imageWait: { cancelled: boolean } | undefined
async function runImageAction(action: (view: InstanceType<typeof VisualDocument>, block: number) => boolean) {
  const target = selectedImage.value
  if (!target || imageBusy.value) return
  imageBusy.value = true
  const wait = imageWait = { cancelled: false }
  try {
    await visual.value?.current()
    imageWait = undefined
    const view = visual.value, selected = selectedImage.value
    if (!active || wait.cancelled || mode.value !== 'visual' || !view || !selected) return
    if (selected.block !== target.block || selected.state.name !== target.state.name) return
    notice.value = ''
    if (action(view, target.block)) await view.current()
  } finally {
    if (imageWait === wait) imageWait = undefined
    imageBusy.value = false
    await nextTick()
    if (imageControlsShown.value) controls.value?.reset()
  }
}
function changeImage(change: MediaChange) { void runImageAction((view, block) => view.changeMedia(block, change)) }
function removeImage() {
  void runImageAction((view, block) => {
    if (!view.removeMedia(block)) return false
    imageControlsClosed.value = true; view.focus()
    return true
  })
}
function closeImageControls() { imageControlsClosed.value = true; visual.value?.focus() }
function openReplace() { if (imageBusy.value) return; imageNames.value = postImages(); modal.value = 'replace' }
function replaceImage(item: MediaItem) {
  modal.value = null
  changeImage({ name: 'source', value: item.name })
}
async function openPreview() { await flushed(); if (!active) return; modal.value = 'preview'; props.preview.setEnabled(true) }
function closeModal() { if (modal.value === 'preview') props.preview.setEnabled(false); modal.value = null }
/** Focuses the active view; `'start'` puts the caret at the start of the body. */
function focus(at?: 'start') {
  if (mode.value === 'visual') { visual.value?.focus(at); return }
  if (at === 'start') source.value?.restoreSelection({ anchor: 0, head: 0, affinity: 'after' })
  source.value?.focus()
}
onBeforeUnmount(() => { active = false; stopSession(); parser.dispose(); trackImage(undefined) })
defineExpose({ selection, settled: flushed, composing, undo: () => { void command('undo') }, redo: () => { void command('redo') }, focus })
</script>

<template>
  <div class="writing-editor">
    <ManagedWritingToolbar :mode="mode" :disabled="disabled" :block-style="mode === 'visual' ? visualStyle : sourceStyle" :text-selected="mode === 'source' || visualText" @command="command" @mode="switchMode()" @preview="openPreview" @remember="remember" />
    <slot name="notices"></slot>
    <div v-if="notice" class="editor-notice" role="status"><span>{{ notice }}</span></div>
    <div v-if="discarded" class="editor-notice" role="alert"><span class="i-carbon-warning notice-warning" aria-hidden="true"></span><span>{{ t('held.notApplied') }}</span><button v-if="discarded.text" @click="showDropped">{{ t('held.showText') }}</button><button @click="discarded = null">{{ t('held.dismiss') }}</button></div>
    <div ref="scroller" class="editor-scroll">
      <article v-show="mode === 'visual'" class="manuscript" :aria-label="t('editor.label')">
        <slot name="head"></slot>
        <p v-if="parser.loading.value" class="projection-status" role="status">{{ t('editor.opening') }}</p>
        <div v-if="parser.failed.value" class="projection-status" role="alert">{{ t('editor.visualUnavailable') }} <button @click="switchMode('source')">{{ t('editor.openTypst') }}</button></div>
        <VisualDocument ref="visual" :session="session" :projection="parser.projection.value" :preview="preview.state.value" :media="media" :refresh-states="tableRefreshStates" :paste-mode="pasteMode" :writer-selection="shownSelection" @request-source="range => switchMode('source', range)" @edit-rejected="editRejected" @request-refresh="id => emit('requestTableRefresh', id)" @request-table-source="id => emit('requestTableSource', id)" @media-selection="selectImage" @block-style="style => visualStyle = style" @text-selected="selected => visualText = selected" @notice="message => notice = message" @pending-uploads="count => emit('pendingUploads', count)" @held="held => emit('held', held)" @discarded="dropped" />
      </article>
      <ManagedSourceEditor v-show="mode === 'source'" ref="source" :session="session" :active="mode === 'source'" :lsp="lsp" @selection="sourceSelection" @rejected="editRejected" @save="emit('save')" />
    </div>
    <TableImportDialog v-if="modal === 'table'" :insertion-error="tableError" @close="closeModal" @insert="importTable" />
    <InsertImageDialog v-if="modal === 'image'" :media="media" :used-names="imageNames" :title="t('imageDialog.title')" :confirm-label="t('imageDialog.insert')" @close="closeModal" @insert="insertImage" />
    <InsertVideoDialog v-if="modal === 'video'" :media="media" @close="closeModal" @insert="insertVideo" />
    <InsertImageDialog v-if="modal === 'replace'" :media="media" :used-names="imageNames" :title="t('imageControls.replaceTitle')" :confirm-label="t('imageControls.replaceConfirm')" @close="closeModal" @insert="replaceImage" />
    <ImageControls v-if="imageControlsShown" :key="selectedImage!.block" ref="controls" :state="selectedImage!.state" :anchor="imageAnchor!" :bounds="imageBounds!" :aria-busy="imageBusy || undefined" @change="changeImage" @replace="openReplace" @remove="removeImage" @close="closeImageControls" @undo="command('undo')" @redo="command('redo')" />
    <ManagedEditorDialog v-if="modal === 'link'" :title="t('link.title')" :close-label="t('link.close')" @close="closeModal"><form @submit.prevent="insertLink"><label>{{ t('link.text') }}<input v-model="linkText" required></label><label>{{ t('link.url') }}<input v-model="linkUrl" type="url" required></label><p v-if="linkError" class="field-error" role="alert">{{ linkError }}</p><div class="modal-actions"><button type="button" @click="closeModal">{{ t('link.cancel') }}</button><button class="primary" type="submit">{{ t('link.submit') }}</button></div></form></ManagedEditorDialog>
    <ManagedEditorDialog v-if="modal === 'discarded' && discarded" :title="t('held.title')" :close-label="t('held.close')" @close="closeModal">
      <textarea class="held-text" readonly :value="discarded.text" :aria-label="t('held.text')"></textarea>
      <p v-if="discarded.other" class="held-other">{{ t('held.other', discarded.other) }}</p>
      <p v-if="copied === 'failed'" class="field-error" role="alert">{{ t('held.copyFailed') }}</p>
      <div class="modal-actions"><button type="button" @click="closeModal">{{ t('held.closeButton') }}</button><button class="primary" type="button" @click="copyDropped">{{ copied === 'copied' ? t('held.copied') : t('held.copy') }}</button></div>
    </ManagedEditorDialog>
    <ManagedEditorDialog v-if="modal === 'preview'" :title="t('preview.title')" :close-label="t('preview.close')" wide @close="closeModal">
      <div class="preview-status" role="status"><span>{{ preview.state.value.status === 'current' ? t('preview.current') : preview.state.value.status === 'loading' ? t('preview.loading') : preview.state.value.status === 'error' ? (preview.html.value ? t('preview.failedWithLast') : t('preview.failed')) : t('preview.stale') }}</span><button @click="preview.compile">{{ t('preview.refresh') }}</button></div>
      <details v-if="preview.state.value.status !== 'idle' && preview.state.value.diagnostics?.length"><summary>{{ t('preview.errors') }}</summary><p v-for="(diagnostic, index) in preview.state.value.diagnostics" :key="index">{{ diagnostic.message }}</p></details>
      <PreviewFrame :preview="preview" />
    </ManagedEditorDialog>
  </div>
</template>
<style scoped>
.writing-editor { display: flex; flex: 1; flex-direction: column; min-width: 0; min-height: 0; }
</style>
