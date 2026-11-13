<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useAdminTheme } from '../../composables/useAdminTheme'
import { emptyArticle, useVisualPostDocument, type VisualPostDocument } from '../../composables/useVisualPostDocument'
import { createDocumentProjection } from '../../composables/visual-post/projection'
import { createDocumentPreview } from '../../composables/visual-post/preview'
import { createDocumentActions } from '../../composables/visual-post/actions'
import { createTableRefresh } from '../../composables/visual-post/refresh'
import { insertSourceTable } from '../../composables/visual-post/source-table'
import { getPostDocument, movePostDocument, restorePostDocument } from '../../api/post-documents'
import { listTableSources, type ConnectionInfo } from '../../api/table-sources'
import { runSourceCommand } from '../../editor/visual/source-commands'
import { createCoordinates } from '../../editor/visual/source-coordinates'
import { encodeTableInput } from '../../editor/visual/table-content'
import type { ParsedTable } from '../../editor/visual/clipboard'
import type { ByteRange, ImportProvenance } from '../../editor/visual/types'
import type { DocumentDraft, EditRejected, PostEditableMetadata, RawSelection } from '../../editor/visual/document-types'
import type { PostDocumentState, PostLocation, SaveCreationContext } from '../../editor/visual/save-flight'
import { countWords } from '../../utils/word-count'
import { toErrorMessage } from '../../utils/error'
import VisualDocument from './VisualDocument.vue'
import ManagedSourceEditor from './ManagedSourceEditor.vue'
import ManagedWritingToolbar from './ManagedWritingToolbar.vue'
import ManagedManuscriptHead from './ManagedManuscriptHead.vue'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
import ManagedArticleSettings from './ManagedArticleSettings.vue'
import ManagedVersionsDialog from './ManagedVersionsDialog.vue'
import TableImportDialog from './TableImportDialog.vue'

const props = defineProps<{ userId: string; author: string; space: string; spaceName: string; category: string; categories: { slug: string; name: string }[];
  draftSessionId: string; initial?: PostDocumentState; file?: { location: PostLocation; document: DocumentDraft; sourceHash: string }; visibility?: string; lsp?: { enabled: boolean; projectRootUri: string } }>()
const emit = defineEmits<{ back: []; saved: [state: PostDocumentState]; restored: [state: PostDocumentState]; attachments: [] }>()
const owner = shallowRef<VisualPostDocument>(), parser = shallowRef<ReturnType<typeof createDocumentProjection>>(), preview = shallowRef<ReturnType<typeof createDocumentPreview>>()
const actions = shallowRef<ReturnType<typeof createDocumentActions>>(), refresh = shallowRef<ReturnType<typeof createTableRefresh>>()
const visual = ref<InstanceType<typeof VisualDocument>>(), source = ref<InstanceType<typeof ManagedSourceEditor>>()
const loading = ref(true), loadError = ref(''), feedback = ref(''), mode = ref<'visual' | 'source'>('visual'), modal = ref<null | 'table' | 'settings' | 'versions' | 'publish' | 'schedule' | 'link' | 'preview' | 'tableSource'>(null)
const customSlug = ref(props.initial?.location.slug ?? props.file?.location.slug ?? ''), category = ref(props.initial?.location.category ?? props.file?.location.category ?? props.category), dueAt = ref(''), linkText = ref(''), linkUrl = ref('https://'), linkError = ref('')
const tableError = ref(''), selectedBinding = ref(''), connections = ref<ConnectionInfo[]>([]), sourceInfoError = ref(''), operationBusy = ref(false)
const theme = useAdminTheme()
const document = computed(() => owner.value?.snapshot.value.document)
const words = computed(() => countWords(document.value?.body ?? ''))
// A saved article's slug is the one the server stored. A first save sends no slug when
// the title gives none here (no Latin letters), and the server derives one from the title.
const slug = computed(() => owner.value?.saved.value?.location.slug ?? (customSlug.value || (document.value?.metadata.title ?? '').toLowerCase().normalize('NFKD').replace(/[\u0300-\u036f]/g, '').replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '')))
const blocked = computed(() => !!owner.value?.busy.value || !!actions.value?.busy.value || !!actions.value?.removing.value || operationBusy.value)
const error = computed(() => owner.value?.error.value || actions.value?.error.value || feedback.value)
const status = computed(() => owner.value?.busy.value ? 'Saving…' : owner.value?.pendingSave.value ? 'Save not confirmed' : owner.value?.conflict.value ? 'Newer saved version available' : owner.value?.dirty.value ? 'Unsaved changes' : owner.value?.saved.value ? 'All changes saved' : 'Not saved')
const binding = computed(() => document.value?.tableSources.find(value => value.id === selectedBinding.value))
const bindingLabel = computed(() => connections.value.find(value => value.id === selectedBinding.value || value.id === binding.value?.connectionId)?.label)
let active = true, remembered: RawSelection = { anchor: 0, head: 0, affinity: 'after' }, stopOwner: (() => void) | undefined
let pendingVisualSelection: RawSelection | undefined
function selection() { return (mode.value === 'source' ? source.value?.selection() : visual.value?.selection()) ?? remembered }
function remember() { remembered = selection() }
async function settled() { await Promise.all([source.value?.settled(), visual.value?.settled()]) }
function composing() { return !!source.value?.composing() || !!visual.value?.composing }
async function switchMode(next?: 'visual' | 'source', range?: ByteRange) {
  await settled(); if (!active || !owner.value) return
  remember(); owner.value.session.closeHistoryGroup()
  if (range) remembered = { anchor: range.from, head: range.to, affinity: 'after' }
  mode.value = next ?? (mode.value === 'visual' ? 'source' : 'visual')
  await nextTick()
  if (mode.value === 'source') { source.value?.restoreSelection(remembered); source.value?.focus() }
  else { pendingVisualSelection = remembered; restoreVisualSelection() }
}
function restoreVisualSelection() { if (mode.value === 'visual' && pendingVisualSelection && visual.value?.restoreSelection(pendingVisualSelection)) { pendingVisualSelection = undefined; visual.value?.focus() } }
watch(() => parser.value?.projection.value, async () => { await nextTick(); restoreVisualSelection() })
function editRejected(error: EditRejected) { feedback.value = error.code === 'limit' ? 'This edit exceeds the document limit.' : 'This change needs Typst source. Open Typst to edit it.' }
async function command(id: string) {
  await settled(); if (!active || !owner.value) return
  const session = owner.value.session; feedback.value = ''
  if (id === 'undo' || id === 'redo') { if (mode.value === 'visual') visual.value?.[id](); else session[id](); return }
  if (id === 'table') { tableError.value = ''; modal.value = 'table'; return }
  if (id === 'link') {
    const body = session.snapshot().document.body, coordinates = createCoordinates(body), a = coordinates.rawByteToUtf16(remembered.anchor), b = coordinates.rawByteToUtf16(remembered.head)
    linkText.value = typeof a === 'number' && typeof b === 'number' ? body.slice(Math.min(a, b), Math.max(a, b)) : ''
    linkUrl.value = 'https://'; linkError.value = ''; modal.value = 'link'; return
  }
  if (mode.value === 'visual') {
    if (id === 'bold' || id === 'italic') { visual.value?.run({ kind: 'inlineMark', mark: id === 'bold' ? 'strong' : 'emphasis', action: 'add' }); return }
    if (['paragraph', 'h1', 'h2', 'h3'].includes(id)) { visual.value?.run({ kind: 'heading', level: id === 'paragraph' ? 0 : Number(id[1]) as 1 | 2 | 3 }); return }
    if (id === 'linebreak') { visual.value?.run({ kind: 'break' }); return }
  }
  if (id === 'paragraph') { sourceParagraph(); return }
  const result = runSourceCommand(id === 'linebreak' ? { kind: 'linebreak' } : { kind: 'snippet', id }, remembered, session)
  if (result.kind === 'rejected') editRejected(result)
  else { remembered = result.selectionAfter; if (mode.value === 'source') source.value?.focus() }
}
function sourceParagraph() {
  const session = owner.value!.session, snapshot = session.snapshot(), coordinates = createCoordinates(snapshot.document.body), selected = coordinates.rawByteToUtf16(remembered.head)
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
  if ('code' in encoded || !linkText.value) { linkError.value = 'Enter link text and a valid HTTP, HTTPS, or email URL.'; return }
  const session = owner.value!.session, snapshot = session.snapshot(), coordinates = createCoordinates(snapshot.document.body)
  const from = Math.min(remembered.anchor, remembered.head), to = Math.max(remembered.anchor, remembered.head), a = coordinates.rawByteToUtf16(from), b = coordinates.rawByteToUtf16(to)
  if (typeof a !== 'number' || typeof b !== 'number') return
  const insert = encoded.rows[0]![0]!.raw, end = from + new TextEncoder().encode(insert).length
  const result = session.transact({ baseRevision: snapshot.revision, origin: 'toolbar', edits: [{ range: { from, to }, expected: snapshot.document.body.slice(a, b), insert }], selection: remembered,
    selectionAfter: { anchor: end, head: end, affinity: 'after' }, historyGroup: `link:${snapshot.revision}` })
  if (result.kind === 'rejected') editRejected(result); else modal.value = null
}
function importTable(value: { input: ParsedTable; provenance?: ImportProvenance }) {
  if (!owner.value) return
  const inserted = mode.value === 'visual' ? visual.value?.importTable(value.input, value.provenance)
    : insertSourceTable(owner.value.session, remembered, value.input, value.provenance).kind === 'applied'
  if (inserted) modal.value = null
  else tableError.value = 'This table could not be inserted here. Open Typst to choose an insertion point.'
}
function editMetadata(patch: Partial<PostEditableMetadata>) { owner.value?.editMetadata(patch, selection()) }
function creation(): SaveCreationContext {
  if (props.file && !owner.value?.saved.value) return { category: props.file.location.category, slug: props.file.location.slug, file: { sourceHash: props.file.sourceHash } }
  return slug.value ? { category: category.value, slug: slug.value } : { category: category.value }
}
function missingLocation(action: 'saving' | 'publishing') {
  return !document.value?.metadata.title.trim() ? `Enter an article title before ${action}.` : !category.value ? `Choose a category before ${action}.` : ''
}
async function save(retry = false) {
  await settled(); if (!active || !owner.value) return
  const missing = retry ? '' : missingLocation('saving')
  if (missing) { feedback.value = missing; return }
  feedback.value = ''
  const result = retry ? await owner.value.retry() : await owner.value.save(creation())
  if (!active || result?.kind !== 'saved') return
  if (owner.value.saved.value && !owner.value.pendingSave.value) emit('saved', owner.value.saved.value)
}
async function openPreview() { await settled(); if (!active) return; modal.value = 'preview'; preview.value?.setEnabled(true) }
function closeModal() { if (modal.value === 'preview') preview.value?.setEnabled(false); modal.value = null }
async function publish() {
  await settled(); if (!active || !actions.value) return
  const missing = missingLocation('publishing')
  if (missing) { feedback.value = missing; return }
  feedback.value = ''
  const kind = modal.value; modal.value = null
  if (kind === 'schedule') await actions.value.schedule(dueAt.value)
  else await actions.value.publish()
  if (active && owner.value?.saved.value && !owner.value.pendingSave.value) emit('saved', owner.value.saved.value)
}
async function applySettings(value: { slug: string; category: string; metadata: Partial<PostEditableMetadata> }) {
  if (!owner.value) return
  editMetadata(value.metadata)
  const location = owner.value.saved.value?.location ?? props.file?.location
  if (location && (location.slug !== value.slug || location.category !== value.category)) {
    operationBusy.value = true
    try {
      if (owner.value.pendingSave.value || owner.value.conflict.value) throw new Error('Resolve the pending save before moving the article.')
      if (!owner.value.saved.value || owner.value.dirty.value) { const result = await owner.value.save(creation()); if (result?.kind !== 'saved') return }
      const saved = owner.value.saved.value!
      const result = await movePostDocument(saved.postId, saved.draftRevision, value.category, value.slug)
      if (!active) return
      if (!await owner.value.resolveConflict(result)) throw new Error('Article moved. Reopen it to load the saved location.')
      emit('saved', result)
    } catch (error) { feedback.value = toErrorMessage(error); return }
    finally { operationBusy.value = false }
  }
  customSlug.value = value.slug; category.value = value.category; closeModal()
}
async function restore(revision: string) {
  await settled()
  const current = owner.value, saved = current?.saved.value
  if (!current || !saved || current.pendingSave.value || !window.confirm('Restore this saved version as the current draft? Unsaved changes will be replaced.')) return
  operationBusy.value = true
  const localRevision = current.snapshot.value.revision
  try {
    const result = await restorePostDocument(saved.postId, saved.draftRevision, revision)
    if (!active) return
    if (current.snapshot.value.revision !== localRevision) { feedback.value = 'Version restored. Later local changes were kept; reopen the article to review them.'; return }
    if (!await current.resolveConflict(result)) throw new Error('Version restored. Reopen the article to load it.')
    await settled()
    if (!active || owner.value !== current) return
    if (current.snapshot.value.revision !== localRevision) { feedback.value = 'Version restored. Later local changes were kept; reopen the article to review them.'; return }
    if (!await current.discardRecovery(localRevision)) throw new Error('Version restored, but local recovery was kept. Reopen the article to review it.')
    await settled()
    if (!active || owner.value !== current) return
    if (current.snapshot.value.revision !== localRevision || composing()) {
      await current.flushRecovery()
      feedback.value = 'Version restored. Later local changes were kept; reopen the article to review them.'
      return
    }
    emit('restored', result)
  } catch (error) { feedback.value = toErrorMessage(error) }
  finally { operationBusy.value = false }
}
async function resolveConflict() {
  const current = owner.value
  if (!current?.saved.value || !window.confirm('Keep your current changes and use the newer saved version as their base? Your next Save will replace that draft.')) return
  try { await current.resolveConflict(await getPostDocument(current.saved.value.postId)) }
  catch (error) { feedback.value = toErrorMessage(error) }
}
async function remove() {
  await settled()
  if (!active || !owner.value?.saved.value || !actions.value) return
  if (!window.confirm(owner.value.dirty.value ? 'Delete this article? Unsaved changes will be lost.' : 'Delete this article?')) return
  closeModal(); await actions.value.remove()
}
watch(() => actions.value?.removed.value, removed => { if (active && removed) emit('back') })
async function tableSource(id: string) {
  selectedBinding.value = id; modal.value = 'tableSource'; sourceInfoError.value = ''
  try { const values = await listTableSources(props.space); if (active) connections.value = values }
  catch (error) { if (active) sourceInfoError.value = toErrorMessage(error) }
}
async function canLeave() {
  await settled()
  if (!owner.value) return true
  const result = await owner.value.flushRecovery()
  return (result.saved && owner.value.recoveryCurrent.value) || !owner.value.dirty.value || window.confirm('Recovery could not be saved on this device. Leave this article and lose changes kept only in this tab?')
}
function beforeUnload(event: BeforeUnloadEvent) { if (owner.value?.dirty.value && !owner.value.recoveryCurrent.value) { event.preventDefault(); event.returnValue = '' } }
function keyboard(event: KeyboardEvent) { if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') { event.preventDefault(); void save() } }
onMounted(async () => {
  try {
    const current = await useVisualPostDocument({ userId: props.userId, space: props.space,
      target: props.initial ? { kind: 'post', postId: props.initial.postId } : { kind: 'draft', draftSessionId: props.draftSessionId },
      initial: props.initial, document: props.file?.document ?? emptyArticle(props.author, props.visibility) })
    if (!active) { await current.dispose(); return }
    owner.value = current
    const pending = current.pendingSave.value
    if (pending?.creation) { customSlug.value = pending.creation.slug ?? ''; category.value = pending.creation.category }
    parser.value = createDocumentProjection(current.session)
    preview.value = createDocumentPreview({ session: current.session, space: props.space, target: () => current.target.value })
    actions.value = createDocumentActions(current, creation)
    refresh.value = createTableRefresh({ session: current.session, space: props.space, target: () => current.target.value, selection, composing })
    stopOwner = current.session.subscribe(change => { remembered = change.selectionAfter })
    window.addEventListener('beforeunload', beforeUnload)
  } catch (error) { if (active) loadError.value = toErrorMessage(error) }
  finally { if (active) loading.value = false }
})
onBeforeUnmount(() => { active = false; stopOwner?.(); parser.value?.dispose(); preview.value?.dispose(); refresh.value?.dispose(); actions.value?.dispose(); void owner.value?.dispose(); window.removeEventListener('beforeunload', beforeUnload) })
defineExpose({ canLeave, owner })
</script>

<template>
  <main class="managed-editor" @keydown="keyboard">
    <aside class="managed-rail" aria-label="Sakka navigation">
      <span class="rail-logo" aria-label="Sakka">S</span>
      <button aria-label="Posts" title="Posts" @click="emit('back')"><span class="i-carbon-document" aria-hidden="true"></span></button>
      <button class="active" aria-label="Editor" title="Editor" @click="closeModal"><span class="i-carbon-edit" aria-hidden="true"></span></button>
      <button aria-label="Attachments" title="Attachments" @click="emit('attachments')"><span class="i-carbon-image" aria-hidden="true"></span></button>
      <span class="rail-rule"></span>
      <button aria-label="Article settings" title="Article settings" :disabled="!owner" @click="modal = 'settings'"><span class="i-carbon-settings-adjust" aria-hidden="true"></span></button>
      <button aria-label="Change theme" title="Change theme" @click="theme.setMode(theme.resolvedMode.value === 'dark' ? 'light' : 'dark')"><span class="i-carbon-contrast" aria-hidden="true"></span></button>
      <span class="rail-spacer"></span><span class="author-avatar" :aria-label="author">{{ author.charAt(0).toUpperCase() }}</span>
    </aside>
    <section class="managed-shell">
      <header class="document-header">
        <div class="document-path"><span>Blog</span><span aria-hidden="true">/</span><span>{{ spaceName }}</span><span class="draft-badge">{{ owner?.saved.value?.publishedRevision ? 'Published' : 'Draft' }}</span></div>
        <div class="document-actions"><span class="save-status" role="status">{{ status }}</span><button :disabled="!owner || blocked" @click="save(!!owner?.pendingSave.value)">{{ owner?.pendingSave.value ? 'Retry save' : 'Save draft' }}</button><button class="primary" :disabled="!owner || blocked" @click="modal = 'publish'">Publish now<span class="i-carbon-arrow-right" aria-hidden="true"></span></button></div>
      </header>
      <ManagedWritingToolbar :mode="mode" :disabled="!owner" @command="command" @mode="switchMode()" @preview="openPreview" @remember="remember" />
      <div v-if="error || owner?.storageMessage.value || actions?.message.value" class="editor-notice" role="status">
        <span>{{ error || actions?.message.value || owner?.storageMessage.value }}</span>
        <button v-if="owner?.conflict.value" @click="modal = 'versions'">Versions</button><button v-if="owner?.conflict.value" @click="resolveConflict">Keep my changes</button>
        <button v-if="actions?.pending.value" :disabled="actions.busy.value || owner?.busy.value" @click="actions.retry">Retry</button>
        <details v-if="owner?.recoveryOutcome.value.error"><summary>Storage details</summary><p>Operation: {{ owner.recoveryOutcome.value.operation }}</p><p>{{ toErrorMessage(owner.recoveryOutcome.value.error) }}</p><p>{{ owner.recoveryOutcome.value.saved ? 'Saved on this device.' : owner.recoveryOutcome.value.fallback.saved ? 'Available only in this tab.' : 'Not saved.' }}</p></details>
      </div>
      <div v-if="loading" class="loading-document" aria-busy="true"><p role="status">Loading draft…</p><div class="skeleton title"></div><div class="skeleton"></div><div class="skeleton"></div></div>
      <p v-else-if="loadError" class="loading-document" role="alert">{{ loadError }}</p>
      <div v-else-if="owner && document && parser && preview" class="editor-scroll">
        <article v-show="mode === 'visual'" class="manuscript" aria-label="Article editor">
          <ManagedManuscriptHead :metadata="document.metadata" :category="category" :reading-minutes="Math.max(1, Math.ceil(words / 200))" @edit="editMetadata" @settings="modal = 'settings'" @history="command($event ? 'redo' : 'undo')" />
          <p v-if="parser.loading.value" class="projection-status" role="status">Opening writing view…</p>
          <div v-if="parser.error.value" class="projection-status" role="alert">{{ parser.error.value }} <button @click="switchMode('source')">Open Typst</button></div>
          <VisualDocument ref="visual" :session="owner.session" :projection="parser.projection.value" :preview="preview.state.value" :refresh-states="refresh?.states.value" @request-source="range => switchMode('source', range)" @edit-rejected="editRejected" @request-refresh="id => refresh?.refresh(id)" @request-table-source="tableSource" />
        </article>
        <ManagedSourceEditor v-show="mode === 'source'" ref="source" :session="owner.session" :active="mode === 'source'" :space="space" :category="category" :slug="owner.saved.value?.location.slug ?? ''" :lsp="lsp" @selection="remembered = $event" @rejected="editRejected" @save="save()" />
      </div>
      <footer class="editor-status"><span>{{ words }} {{ words === 1 ? 'word' : 'words' }}</span><span>Typst document</span><span v-if="owner?.recovered.value">Recovered from this device</span><button v-if="owner?.saved.value" @click="modal = 'versions'">Versions</button></footer>
    </section>
    <TableImportDialog v-if="modal === 'table'" :insertion-error="tableError" @close="closeModal" @insert="importTable" />
    <ManagedArticleSettings v-if="modal === 'settings' && document && owner" :metadata="document.metadata" :slug="slug" :category="category" :categories="categories" :schedule="owner.saved.value?.schedule" :saved="!!owner.saved.value" :busy="blocked" @close="closeModal" @apply="applySettings" @schedule="modal = 'schedule'" @cancel-schedule="actions?.cancelSchedule()" @versions="modal = 'versions'" @delete="remove" />
    <ManagedVersionsDialog v-if="modal === 'versions' && owner?.saved.value" :post-id="owner.saved.value.postId" :space="space" :busy="blocked" @close="closeModal" @restore="restore" />
    <ManagedEditorDialog v-if="modal === 'publish' || modal === 'schedule'" :title="modal === 'schedule' ? 'Schedule article' : 'Publish article'" @close="closeModal">
      <p class="publish-article-title">{{ document?.metadata.title || 'Untitled article' }}</p>
      <dl><div><dt>Space</dt><dd>{{ spaceName }}</dd></div><div><dt>Visibility</dt><dd>{{ document?.metadata.visibility }}</dd></div><div><dt>Publish</dt><dd>{{ modal === 'schedule' ? 'Scheduled time' : 'Now' }}</dd></div></dl>
      <label v-if="modal === 'schedule'">Publication time<input v-model="dueAt" type="datetime-local" required></label>
      <p v-else>{{ document?.metadata.visibility === 'public' ? 'Your article will be visible to everyone.' : document?.metadata.visibility === 'unlisted' ? 'Anyone with the address can read this article.' : 'Only people with access can read this article.' }}</p>
      <div class="modal-actions"><button @click="closeModal">Cancel</button><button class="primary" :disabled="blocked || (modal === 'schedule' && !dueAt)" @click="publish">{{ modal === 'schedule' ? 'Schedule' : 'Publish now' }}</button></div>
    </ManagedEditorDialog>
    <ManagedEditorDialog v-if="modal === 'link'" title="Insert link" @close="closeModal"><form @submit.prevent="insertLink"><label>Text<input v-model="linkText" required></label><label>URL<input v-model="linkUrl" type="url" required></label><p v-if="linkError" class="field-error" role="alert">{{ linkError }}</p><div class="modal-actions"><button type="button" @click="closeModal">Cancel</button><button class="primary" type="submit">Insert link</button></div></form></ManagedEditorDialog>
    <ManagedEditorDialog v-if="modal === 'preview' && preview" title="Article preview" wide @close="closeModal">
      <div class="preview-status" role="status"><span>{{ preview.state.value.status === 'current' ? 'Preview up to date' : preview.state.value.status === 'loading' ? 'Compiling preview…' : preview.state.value.status === 'error' ? (preview.html.value ? 'Preview failed. Showing the last successful preview.' : 'Preview failed.') : 'Preview is out of date.' }}</span><button @click="preview.compile">Refresh</button></div>
      <details v-if="preview.state.value.status !== 'idle' && preview.state.value.diagnostics?.length"><summary>Preview errors</summary><p v-for="(diagnostic, index) in preview.state.value.diagnostics" :key="index">{{ diagnostic.message }}</p></details>
      <iframe v-if="preview.html.value" class="article-preview" title="Article preview" sandbox="" referrerpolicy="no-referrer" :srcdoc="preview.html.value"></iframe>
    </ManagedEditorDialog>
    <ManagedEditorDialog v-if="modal === 'tableSource'" title="Table source" @close="closeModal"><p v-if="sourceInfoError" class="field-error">{{ sourceInfoError }}</p><dl v-if="binding"><div><dt>Source</dt><dd>{{ bindingLabel || 'Unavailable source' }}</dd></div><div><dt>Status</dt><dd>{{ binding.resolution === 'linked' ? 'Linked' : 'Unresolved' }}</dd></div><div><dt>Updated at</dt><dd>{{ new Date(binding.snapshot.fetchedAt).toLocaleString() }}</dd></div></dl><div class="modal-actions"><button class="primary" @click="closeModal">Done</button></div></ManagedEditorDialog>
  </main>
</template>
<style src="./managed-editor.css"></style>
