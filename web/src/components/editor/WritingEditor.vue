<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import { useWritingEditorI18n } from '../../composables/useWritingEditorI18n'
import { createDocumentProjection } from '../../composables/visual-post/projection'
import { insertSourceTable } from '../../composables/visual-post/source-table'
import type { LspConfig } from '../../composables/useCodemirror'
import { runSourceCommand } from '../../editor/visual/source-commands'
import { createCoordinates } from '../../editor/visual/source-coordinates'
import { encodeTableInput } from '../../editor/visual/table-content'
import type { MediaChange } from '../../editor/visual/media-edit'
import type { EditorMediaOperations, EditorPreview, MediaItem, MediaSelection, PasteMode } from '../../editor/visual/editor-host'
import type { ParsedTable } from '../../editor/visual/clipboard'
import type { ByteRange, ImportProvenance } from '../../editor/visual/types'
import type { EditRejected, RawSelection, SourceSession } from '../../editor/visual/document-types'
import type { TableRefreshState } from '../../editor/visual/tiptap-table-view'
import VisualDocument from './VisualDocument.vue'
import ManagedSourceEditor from './ManagedSourceEditor.vue'
import ManagedWritingToolbar from './ManagedWritingToolbar.vue'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
import TableImportDialog from './TableImportDialog.vue'
import InsertImageDialog from './InsertImageDialog.vue'
import ImageControls from './ImageControls.vue'

const props = withDefaults(defineProps<{ session: SourceSession; preview: EditorPreview; media: EditorMediaOperations; lsp?: LspConfig; tableRefreshStates?: Record<string, TableRefreshState>; disabled?: boolean; pasteMode?: PasteMode }>(), { pasteMode: 'formatted' })
const emit = defineEmits<{ save: []; requestTableRefresh: [bindingId: string]; requestTableSource: [bindingId: string] }>()
const { t } = useWritingEditorI18n()
const visual = ref<InstanceType<typeof VisualDocument>>(), source = ref<InstanceType<typeof ManagedSourceEditor>>()
const mode = ref<'visual' | 'source'>('visual'), modal = ref<null | 'table' | 'image' | 'replace' | 'link' | 'preview'>(null), notice = ref('')
const linkText = ref(''), linkUrl = ref('https://'), linkError = ref(''), tableError = ref(''), imageNames = ref<string[]>([])
const parser = createDocumentProjection(props.session)
let active = true, remembered: RawSelection = { anchor: 0, head: 0, affinity: 'after' }
let pendingVisualSelection: RawSelection | undefined
const stopSession = props.session.subscribe(change => { remembered = change.selectionAfter })
function selection() { return (mode.value === 'source' ? source.value?.selection() : visual.value?.selection()) ?? remembered }
function remember() { remembered = selection() }
async function settled() { await Promise.all([source.value?.settled(), visual.value?.settled()]) }
function composing() { return !!source.value?.composing() || !!visual.value?.composing }
async function switchMode(next?: 'visual' | 'source', range?: ByteRange) {
  await settled(); if (!active) return
  remember(); props.session.closeHistoryGroup()
  if (range) remembered = { anchor: range.from, head: range.to, affinity: 'after' }
  mode.value = next ?? (mode.value === 'visual' ? 'source' : 'visual')
  await nextTick()
  if (mode.value === 'source') { source.value?.restoreSelection(remembered); source.value?.focus() }
  else { pendingVisualSelection = remembered; restoreVisualSelection() }
}
function restoreVisualSelection() { if (mode.value === 'visual' && pendingVisualSelection && visual.value?.restoreSelection(pendingVisualSelection)) { pendingVisualSelection = undefined; visual.value?.focus() } }
watch(() => parser.projection.value, async () => { await nextTick(); restoreVisualSelection() })
function editRejected(error: EditRejected) { notice.value = error.code === 'limit' ? t('editor.limitExceeded') : t('editor.needsTypst') }
async function command(id: string) {
  await settled(); if (!active) return
  const session = props.session; notice.value = ''
  if (id === 'undo' || id === 'redo') { if (mode.value === 'visual') visual.value?.[id](); else session[id](); return }
  if (id === 'table') { tableError.value = ''; modal.value = 'table'; return }
  if (id === 'image') { imageNames.value = postImages(); modal.value = 'image'; return }
  if (id === 'link') {
    const body = session.snapshot().document.body, coordinates = createCoordinates(body), a = coordinates.rawByteToUtf16(remembered.anchor), b = coordinates.rawByteToUtf16(remembered.head)
    linkText.value = typeof a === 'number' && typeof b === 'number' ? body.slice(Math.min(a, b), Math.max(a, b)) : ''
    linkUrl.value = 'https://'; linkError.value = ''; modal.value = 'link'; return
  }
  if (mode.value === 'visual') {
    if (id === 'bold' || id === 'italic') { visual.value?.run({ kind: 'inlineMark', mark: id === 'bold' ? 'strong' : 'emphasis', action: 'toggle' }); return }
    if (['paragraph', 'h1', 'h2', 'h3'].includes(id)) { visual.value?.run({ kind: 'heading', level: id === 'paragraph' ? 0 : Number(id[1]) as 1 | 2 | 3 }); return }
    if (id === 'linebreak') { visual.value?.run({ kind: 'break' }); return }
  }
  if (id === 'paragraph') { sourceParagraph(); return }
  const result = runSourceCommand(id === 'linebreak' ? { kind: 'linebreak' } : { kind: 'snippet', id }, remembered, session)
  if (result.kind === 'rejected') editRejected(result)
  else { remembered = result.selectionAfter; if (mode.value === 'source') source.value?.focus() }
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
function insertLink() {
  const encoded = encodeTableInput({ header: false, rows: [[[ { kind: 'link', href: linkUrl.value, children: [{ kind: 'text', text: linkText.value }] } ]]] })
  if ('code' in encoded || !linkText.value) { linkError.value = t('link.invalid'); return }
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
  if (visual.value?.insertMedia({ call: 'media', name: item.name })) visual.value?.focus()
}

// The selected picture, and whether its controls were closed while it stayed selected.
const selectedImage = shallowRef<MediaSelection>(), imageControlsClosed = ref(false), imageAnchor = shallowRef<DOMRect>()
const controls = ref<InstanceType<typeof ImageControls>>(), scroller = ref<HTMLElement>(), imageInView = ref(true)
// The picture is followed while its controls are open, also while it is scrolled out of view and they are hidden.
const imageTracked = computed(() => mode.value === 'visual' && !!selectedImage.value && !imageControlsClosed.value)
const imageControlsShown = computed(() => imageTracked.value && !!imageAnchor.value && imageInView.value)
let anchorFrame = 0, resizes: ResizeObserver | undefined
function measureImage() {
  anchorFrame = 0
  const anchor = selectedImage.value?.element.getBoundingClientRect(), view = scroller.value?.getBoundingClientRect()
  imageAnchor.value = anchor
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
  if (value && renamed?.block === value.block && renamed.name === value.state.name) renamed = undefined
  selectedImage.value = value
  measureImage()
}

/**
 * Changes, Replace and Remove from the image controls run one at a time, each once the writing view has
 * caught up with the previous one. Each names the picture it was made for: its block, and the file the
 * block held then. An action whose block no longer holds that picture when its turn comes is dropped.
 */
type ImageAction = { block: number; name: string; started: boolean } & ({ kind: 'change'; change: MediaChange } | { kind: 'remove' })
const imageActions: ImageAction[] = []
let imageActionsRunning = false
// The file a queued Replace puts in a block, for the actions queued after it.
let renamed: { block: number; name: string } | undefined
function queueImageAction(action: { kind: 'change'; change: MediaChange } | { kind: 'remove' }) {
  const selected = selectedImage.value
  if (!selected) return
  const block = selected.block
  // Nothing follows a Remove.
  if (imageActions.some(queued => queued.block === block && queued.kind === 'remove')) { controls.value?.reset(); return }
  const name = renamed?.block === block ? renamed.name : selected.state.name
  if (action.kind === 'change' && action.change.name === 'source') renamed = { block, name: action.change.value }
  // A change of an argument that already waits replaces the waiting value: a held arrow key makes one change.
  const waiting = action.kind === 'change' ? imageActions.find(queued => !queued.started && queued.block === block && queued.kind === 'change' && queued.change.name === action.change.name) : undefined
  if (waiting?.kind === 'change' && action.kind === 'change') waiting.change = action.change
  else imageActions.push({ ...action, block, name, started: false })
  void runImageActions()
}
async function runImageActions() {
  if (imageActionsRunning) return
  imageActionsRunning = true
  try {
    while (imageActions.length) {
      const action = imageActions[0]!
      await visual.value?.current()
      if (!active) return
      action.started = true
      imageActions.shift()
      runImageAction(action)
    }
  } finally { imageActionsRunning = false }
}
function runImageAction(action: ImageAction) {
  const view = visual.value
  let applied = false
  if (view && view.mediaState(action.block)?.name === action.name) {
    notice.value = ''
    applied = action.kind === 'remove' ? view.removeMedia(action.block) : view.changeMedia(action.block, action.change)
  }
  if (!applied) {
    if (action.kind === 'change' && action.change.name === 'source' && renamed?.block === action.block) renamed = undefined
    controls.value?.reset()
  } else if (action.kind === 'remove') { imageControlsClosed.value = true; view!.focus() }
}
function closeImageControls() { imageControlsClosed.value = true; visual.value?.focus() }
function openReplace() { imageNames.value = postImages(); modal.value = 'replace' }
function replaceImage(item: MediaItem) {
  modal.value = null
  queueImageAction({ kind: 'change', change: { name: 'source', value: item.name } })
}
async function openPreview() { await settled(); if (!active) return; modal.value = 'preview'; props.preview.setEnabled(true) }
function closeModal() { if (modal.value === 'preview') props.preview.setEnabled(false); modal.value = null }
function focus() { if (mode.value === 'source') source.value?.focus(); else visual.value?.focus() }
onBeforeUnmount(() => { active = false; stopSession(); parser.dispose(); trackImage(undefined) })
defineExpose({ selection, settled, composing, undo: () => { void command('undo') }, redo: () => { void command('redo') }, focus })
</script>

<template>
  <div class="writing-editor">
    <ManagedWritingToolbar :mode="mode" :disabled="disabled" @command="command" @mode="switchMode()" @preview="openPreview" @remember="remember" />
    <slot name="notices"></slot>
    <div v-if="notice" class="editor-notice" role="status"><span>{{ notice }}</span></div>
    <div ref="scroller" class="editor-scroll">
      <article v-show="mode === 'visual'" class="manuscript" :aria-label="t('editor.label')">
        <slot name="head"></slot>
        <p v-if="parser.loading.value" class="projection-status" role="status">{{ t('editor.opening') }}</p>
        <div v-if="parser.failed.value" class="projection-status" role="alert">{{ t('editor.visualUnavailable') }} <button @click="switchMode('source')">{{ t('editor.openTypst') }}</button></div>
        <VisualDocument ref="visual" :session="session" :projection="parser.projection.value" :preview="preview.state.value" :media="media" :refresh-states="tableRefreshStates" :paste-mode="pasteMode" @request-source="range => switchMode('source', range)" @edit-rejected="editRejected" @request-refresh="id => emit('requestTableRefresh', id)" @request-table-source="id => emit('requestTableSource', id)" @media-selection="selectImage" />
      </article>
      <ManagedSourceEditor v-show="mode === 'source'" ref="source" :session="session" :active="mode === 'source'" :lsp="lsp" @selection="remembered = $event" @rejected="editRejected" @save="emit('save')" />
    </div>
    <TableImportDialog v-if="modal === 'table'" :insertion-error="tableError" @close="closeModal" @insert="importTable" />
    <InsertImageDialog v-if="modal === 'image'" :media="media" :used-names="imageNames" :title="t('imageDialog.title')" :confirm-label="t('imageDialog.insert')" @close="closeModal" @insert="insertImage" />
    <InsertImageDialog v-if="modal === 'replace'" :media="media" :used-names="imageNames" :title="t('imageControls.replaceTitle')" :confirm-label="t('imageControls.replaceConfirm')" @close="closeModal" @insert="replaceImage" />
    <ImageControls v-if="imageControlsShown" ref="controls" :state="selectedImage!.state" :anchor="imageAnchor!" @change="change => queueImageAction({ kind: 'change', change })" @replace="openReplace" @remove="queueImageAction({ kind: 'remove' })" @close="closeImageControls" @undo="command('undo')" @redo="command('redo')" />
    <ManagedEditorDialog v-if="modal === 'link'" :title="t('link.title')" @close="closeModal"><form @submit.prevent="insertLink"><label>{{ t('link.text') }}<input v-model="linkText" required></label><label>{{ t('link.url') }}<input v-model="linkUrl" type="url" required></label><p v-if="linkError" class="field-error" role="alert">{{ linkError }}</p><div class="modal-actions"><button type="button" @click="closeModal">{{ t('link.cancel') }}</button><button class="primary" type="submit">{{ t('link.submit') }}</button></div></form></ManagedEditorDialog>
    <ManagedEditorDialog v-if="modal === 'preview'" :title="t('preview.title')" wide @close="closeModal">
      <div class="preview-status" role="status"><span>{{ preview.state.value.status === 'current' ? t('preview.current') : preview.state.value.status === 'loading' ? t('preview.loading') : preview.state.value.status === 'error' ? (preview.html.value ? t('preview.failedWithLast') : t('preview.failed')) : t('preview.stale') }}</span><button @click="preview.compile">{{ t('preview.refresh') }}</button></div>
      <details v-if="preview.state.value.status !== 'idle' && preview.state.value.diagnostics?.length"><summary>{{ t('preview.errors') }}</summary><p v-for="(diagnostic, index) in preview.state.value.diagnostics" :key="index">{{ diagnostic.message }}</p></details>
      <iframe v-if="preview.html.value" class="article-preview" :title="t('preview.title')" sandbox="" referrerpolicy="no-referrer" :srcdoc="preview.html.value"></iframe>
    </ManagedEditorDialog>
  </div>
</template>
<style scoped>
.writing-editor { display: flex; flex: 1; flex-direction: column; min-width: 0; min-height: 0; }
</style>
