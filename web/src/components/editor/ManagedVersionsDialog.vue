<script setup lang="ts">
import { computed, inject, onBeforeUnmount, onMounted, ref, shallowRef, useId, watch } from 'vue'
import { downloadDocumentRevision, getDraftSlotSource, getPostVersions, getPublishedVersionSource, getRevisionDocument, type VersionSource } from '../../api/post-documents'
import type { DraftSlotEntry, PostSchedule, PublishedVersion } from '../../api/generated'
import { createSourceSession } from '../../editor/visual/source-session'
import { createDocumentPreview } from '../../composables/visual-post/preview'
import { openGate, sessionGateKey } from '../../composables/visual-post/session-gate'
import { toErrorMessage } from '../../utils/error'
import { formatDateTime } from '../../utils/time-format'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
import SourceDiff from './SourceDiff.vue'
import PreviewFrame from './PreviewFrame.vue'
import AnchoredPanel from '../ui/AnchoredPanel.vue'

const props = defineProps<{ postId: string; space: string; schedule: PostSchedule | null; busy?: boolean }>()
const emit = defineEmits<{ close: []; restore: [source: { publishedVersion: number } | { draftSlot: number }] }>()
const { t, dateLocale } = usePostPageI18n()
/** The post page's gate, so no version loads while the page is signed out. */
const gate = inject(sessionGateKey, openGate)
type Entry = { kind: 'published'; item: PublishedVersion } | { kind: 'draft'; item: DraftSlotEntry }
const keyOf = (entry: Entry) => entry.kind === 'published' ? `published-${entry.item.version}` : `draft-${entry.item.slot}`
const published = ref<PublishedVersion[]>([]), drafts = ref<DraftSlotEntry[]>([]), publishedTotal = ref(0)
const loading = ref(true), loadingOlder = ref(false)
/**
 * Each failure stays with the part that failed: the list, the next page of published versions, the selected
 * version's comparison or its preview. A failed download shows the request's own words until the next action.
 */
const listFailed = ref(false), olderFailed = ref(false), sourceFailed = ref(false), previewFailed = ref(false), downloadError = ref('')
const selected = shallowRef<Entry>(), source = shallowRef<VersionSource>(), sourceLoading = ref(false), tab = ref<'changes' | 'preview'>('changes')
const preview = shallowRef<ReturnType<typeof createDocumentPreview>>()
const tabId = useId()
let listEpoch = 0, epoch = 0, disposed = false
const date = (value: number | string) => formatDateTime(value, dateLocale.value)
const isSelected = (entry: Entry) => !!selected.value && keyOf(selected.value) === keyOf(entry)
/** The draft a waiting schedule publishes. */
const scheduledRevision = computed(() => props.schedule?.state === 'waiting' ? props.schedule.savedRevision : null)
const moreOlder = computed(() => published.value.length < publishedTotal.value)

/** The entry the selected one was compared with: the next older one in its group; the oldest draft against the published version. */
const compared = computed(() => {
  const entry = selected.value
  if (!entry || !source.value || source.value.previousSource === null) return ''
  if (entry.kind === 'draft') {
    const older = drafts.value[drafts.value.findIndex(item => item.slot === entry.item.slot) + 1]
    return older ? t('versions.comparedWith', { date: date(older.savedAt) }) : t('versions.comparedWithPublished')
  }
  const older = published.value[published.value.findIndex(item => item.version === entry.item.version) + 1]
  return older ? t('versions.comparedWith', { date: date(older.publishedAt) }) : ''
})

async function load() {
  const current = ++listEpoch
  loading.value = true; listFailed.value = false; olderFailed.value = false; loadingOlder.value = false
  try {
    const list = await gate(() => getPostVersions(props.postId))
    if (disposed || current !== listEpoch) return
    published.value = list.published; drafts.value = list.drafts; publishedTotal.value = list.publishedTotal
    const first: Entry | undefined = list.drafts[0] ? { kind: 'draft', item: list.drafts[0] } : list.published[0] ? { kind: 'published', item: list.published[0] } : undefined
    if (first) await select(first)
  } catch { if (!disposed && current === listEpoch) listFailed.value = true }
  finally { if (!disposed && current === listEpoch) loading.value = false }
}
/** The next page of published versions; drafts come only with the first page. */
async function loadOlder() {
  const before = published.value.at(-1)?.version, current = listEpoch
  if (disposed || loadingOlder.value || !moreOlder.value || before === undefined) return
  loadingOlder.value = true; olderFailed.value = false
  try {
    const list = await gate(() => getPostVersions(props.postId, before))
    if (disposed || current !== listEpoch) return
    const older = list.published.filter(item => item.version < before)
    published.value = [...published.value, ...older]
    publishedTotal.value = older.length ? list.publishedTotal : published.value.length
  } catch { if (!disposed && current === listEpoch) olderFailed.value = true }
  finally { if (!disposed && current === listEpoch) loadingOlder.value = false }
}
// Older published versions load when the last loaded one scrolls into view, where they are added.
const list = ref<HTMLElement>()
let olderObserver: IntersectionObserver | undefined
watch([() => published.value.length, moreOlder, list], () => {
  olderObserver?.disconnect(); olderObserver = undefined
  const last = list.value?.querySelector('[data-oldest-loaded]')
  if (!moreOlder.value || !last || typeof IntersectionObserver === 'undefined') return
  olderObserver = new IntersectionObserver(entries => { if (entries.some(entry => entry.isIntersecting)) void loadOlder() })
  olderObserver.observe(last)
}, { flush: 'post' })

function disposePreview() { preview.value?.dispose(); preview.value = undefined }
async function select(entry: Entry) {
  const current = ++epoch
  selected.value = entry; source.value = undefined; sourceFailed.value = false; previewFailed.value = false; downloadError.value = ''; sourceLoading.value = true
  disposePreview()
  // The oldest loaded version is compared with one not loaded yet; load it so the comparison has its date.
  const last = entry.kind === 'published' && published.value.at(-1)?.version === entry.item.version && moreOlder.value
  try {
    const [next] = await Promise.all([gate(() => entry.kind === 'draft' ? getDraftSlotSource(props.postId, entry.item.slot) : getPublishedVersionSource(props.postId, entry.item.version)), last ? loadOlder() : undefined])
    if (disposed || current !== epoch) return
    source.value = next
  } catch { if (!disposed && current === epoch) sourceFailed.value = true }
  finally { if (!disposed && current === epoch) sourceLoading.value = false }
  if (disposed || current !== epoch) return
  if (tab.value === 'preview') await showPreview()
}
async function showPreview() {
  tab.value = 'preview'; downloadError.value = ''
  const entry = selected.value, current = epoch
  if (!entry || disposed) return
  if (preview.value) { preview.value.setEnabled(true); return }
  previewFailed.value = false
  try {
    const document = await gate(() => getRevisionDocument(props.postId, entry.item.revision))
    if (disposed || current !== epoch || tab.value !== 'preview' || preview.value) return
    preview.value = createDocumentPreview({ session: createSourceSession(document), space: props.space, target: () => ({ kind: 'post', postId: props.postId }), page: true, gate })
    preview.value.setEnabled(true)
    await preview.value.compile()
  } catch { if (!disposed && current === epoch) previewFailed.value = true }
}
const changesTab = ref<HTMLButtonElement>(), previewTab = ref<HTMLButtonElement>()
/** Left and Right move between the two tabs and show the one they reach. */
function switchTab() {
  if (tab.value === 'changes') {
    if (!selected.value) return
    previewTab.value?.focus(); void showPreview()
  } else { changesTab.value?.focus(); showChanges() }
}
function showChanges() { tab.value = 'changes'; downloadError.value = ''; preview.value?.setEnabled(false) }

async function download(format: 'source' | 'bundle') {
  const revision = selected.value?.item.revision
  if (!revision) return
  downloadError.value = ''
  try {
    const blob = await gate(() => downloadDocumentRevision(props.postId, revision, format))
    if (disposed) return
    const url = URL.createObjectURL(blob), anchor = document.createElement('a')
    anchor.href = url; anchor.download = `article-${revision}.${format === 'source' ? 'typ' : 'json'}`; anchor.click(); setTimeout(() => URL.revokeObjectURL(url), 1000)
  } catch (reason) { if (!disposed) downloadError.value = toErrorMessage(reason) }
}
const restorable = computed(() => !!selected.value && !(selected.value.kind === 'draft' && selected.value.item.current))
function restore() {
  const entry = selected.value
  if (!entry || !restorable.value || props.busy) return
  emit('restore', entry.kind === 'draft' ? { draftSlot: entry.item.slot } : { publishedVersion: entry.item.version })
}
onMounted(load)
onBeforeUnmount(() => { disposed = true; epoch++; disposePreview(); olderObserver?.disconnect() })
</script>
<template>
  <ManagedEditorDialog :title="t('versions.title')" :close-label="t('dialog.close', { title: t('versions.title').toLowerCase() })" wide @close="emit('close')">
    <div class="version-layout" :aria-busy="loading">
      <nav ref="list" :aria-label="t('versions.list')" :aria-busy="loadingOlder">
        <p v-if="listFailed" class="field-error" role="alert">{{ t('versions.loadFailed') }} <button type="button" @click="load">{{ t('versions.retry') }}</button></p>
        <p v-else-if="!published.length && !drafts.length">{{ loading ? t('versions.loadingList') : t('versions.none') }}</p>
        <template v-if="published.length">
          <div class="version-group">{{ t('versions.published') }}</div>
          <button v-for="(item, index) in published" :key="`published-${item.version}`" type="button" class="version-row" :data-oldest-loaded="index === published.length - 1 ? '' : undefined" :aria-current="isSelected({ kind: 'published', item }) ? 'true' : undefined" @click="select({ kind: 'published', item })">
            <span class="version-top"><strong>{{ date(item.publishedAt) }}</strong></span>
            <span v-if="item.publishedBy" class="version-person">{{ item.publishedBy.name }}</span>
            <span v-if="item.note !== null" class="version-note">{{ item.note }}</span>
          </button>
          <p v-if="olderFailed" class="field-error" role="alert">{{ t('versions.loadFailed') }} <button type="button" @click="loadOlder">{{ t('versions.retry') }}</button></p>
        </template>
        <template v-if="drafts.length">
          <div class="version-group">{{ t('versions.drafts') }}</div>
          <button v-for="(item, index) in drafts" :key="`draft-${item.slot}`" type="button" class="version-row" :aria-current="isSelected({ kind: 'draft', item }) ? 'true' : undefined" @click="select({ kind: 'draft', item })">
            <span class="version-top"><strong>{{ date(item.savedAt) }}</strong><span v-if="index === 0" class="version-mark accent">{{ t('versions.latest') }}</span></span>
            <span v-if="item.savedBy" class="version-person">{{ item.savedBy.name }}</span>
            <span v-if="schedule && item.revision === scheduledRevision" class="version-mark"><span class="i-carbon-time" aria-hidden="true"></span>{{ t('versions.willPublish', { date: date(schedule.dueAt) }) }}</span>
          </button>
        </template>
      </nav>
      <section class="version-content">
        <div class="version-bar">
          <div class="version-tabs" role="tablist" @keydown.left.exact.prevent="switchTab" @keydown.right.exact.prevent="switchTab">
            <button :id="`${tabId}-changes`" ref="changesTab" type="button" role="tab" :aria-selected="tab === 'changes'" :tabindex="tab === 'changes' ? 0 : -1" :aria-controls="`${tabId}-panel`" @click="showChanges">{{ t('versions.changes') }}</button>
            <button :id="`${tabId}-preview`" ref="previewTab" type="button" role="tab" :aria-selected="tab === 'preview'" :tabindex="tab === 'preview' ? 0 : -1" :aria-controls="`${tabId}-panel`" :disabled="!selected" @click="showPreview">{{ t('versions.preview') }}</button>
          </div>
          <span v-if="tab === 'changes' && compared" class="version-compared">{{ compared }}</span>
        </div>
        <div :id="`${tabId}-panel`" role="tabpanel" class="version-panel" :aria-labelledby="`${tabId}-${tab}`">
          <p v-if="downloadError" class="field-error" role="alert">{{ downloadError }}</p>
          <template v-if="tab === 'changes'">
            <p v-if="sourceLoading" role="status">{{ t('versions.loading') }}</p>
            <p v-else-if="sourceFailed" class="field-error" role="alert">{{ t('versions.loadFailed') }} <button type="button" @click="selected && select(selected)">{{ t('versions.retry') }}</button></p>
            <SourceDiff v-else-if="source" :before="source.previousSource ?? ''" :after="source.source" layout="unified" />
          </template>
          <template v-else>
            <p v-if="previewFailed" class="field-error" role="alert">{{ t('versions.previewFailed') }} <button type="button" @click="showPreview">{{ t('versions.retry') }}</button></p>
            <p v-else-if="!preview || (preview.state.value.status === 'loading' && !preview.html.value && !preview.frame.value)" role="status">{{ t('versions.compiling') }}</p>
            <p v-else-if="preview.state.value.status === 'error'" class="field-error" role="alert">{{ t('versions.previewFailed') }} <button type="button" @click="preview.compile">{{ t('versions.retry') }}</button></p>
            <PreviewFrame v-if="preview" :preview="preview" :title="t('versions.previewTitle')" />
          </template>
        </div>
      </section>
    </div>
    <div class="modal-actions">
      <div class="version-more">
        <AnchoredPanel :label="t('versions.more')" inline :disabled="!selected">
          <template #trigger><span class="i-carbon-overflow-menu-horizontal" aria-hidden="true"></span>{{ t('versions.more') }}</template>
          <template #default="{ close }">
            <button type="button" class="panel-option" @click="close(); download('source')"><span class="i-carbon-download" aria-hidden="true"></span>{{ t('versions.downloadTypst') }}</button>
            <button type="button" class="panel-option" @click="close(); download('bundle')"><span class="i-carbon-download" aria-hidden="true"></span>{{ t('versions.downloadBundle') }}</button>
          </template>
        </AnchoredPanel>
      </div>
      <button type="button" class="primary" :disabled="!restorable || busy" @click="restore">{{ t('versions.restore') }}</button>
    </div>
  </ManagedEditorDialog>
</template>
<style scoped>
/* The list and the content share one height; the preview fills the content panel. */
.version-layout { display: grid; grid-template-columns: 260px minmax(0, 1fr); gap: 20px; height: min(70dvh, 760px); }
.version-layout nav { display: flex; flex-direction: column; gap: 6px; min-height: 0; overflow: auto; padding: 2px; }
.version-layout nav p { margin: 0; color: var(--admin-muted); }
.version-group { margin: 4px 0 2px; color: var(--admin-muted); font-size: 11px; font-weight: 600; line-height: 1.4; letter-spacing: .08em; text-transform: uppercase; }
.version-group:not(:first-child) { margin-top: 14px; }
.managed-dialog .version-row { display: grid; flex: none; gap: 2px; width: 100%; padding: 8px 11px; text-align: left; line-height: 1.45; }
.managed-dialog .version-row[aria-current='true'] { border-color: var(--admin-accent); background: var(--admin-accent-soft); }
.version-top { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
.version-person { color: var(--admin-muted); font-size: 11px; }
.version-note { overflow: hidden; font-size: 12px; text-overflow: ellipsis; white-space: nowrap; }
.version-mark { display: inline-flex; align-items: center; justify-self: start; gap: 4px; padding: 1px 6px; border: 1px solid var(--admin-border); border-radius: 3px; color: var(--admin-muted); font-size: 10px; white-space: nowrap; }
.version-mark.accent { border-color: color-mix(in srgb, var(--admin-accent) 40%, transparent); color: var(--admin-accent); }
.version-mark > span { width: 11px; height: 11px; }
.version-content { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
.version-bar { display: flex; flex-wrap: wrap; gap: 2px; margin-bottom: 12px; border-bottom: 1px solid var(--admin-border); }
.version-tabs { display: flex; gap: 2px; }
.managed-dialog .version-tabs button { min-height: 36px; margin-bottom: -1px; padding: 7px 12px; border: 0; border-bottom: 2px solid transparent; border-radius: 0; background: none; color: var(--admin-muted); font-weight: 500; }
.managed-dialog .version-tabs button[aria-selected='true'] { border-bottom-color: var(--admin-accent); color: var(--admin-fg); }
.version-compared { align-self: center; margin-left: auto; color: var(--admin-muted); font-size: 12px; }
.version-panel { display: flex; flex: 1; flex-direction: column; min-height: 0; overflow: auto; }
.version-panel > * { flex: none; }
.version-panel :deep(.article-preview) { flex: 1; height: auto; min-height: 0; }
.version-panel > p { margin: 0 0 12px; }
.version-more :deep(.anchored-trigger) { gap: 8px; min-height: 38px; padding: 7px 15px; border-color: var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); font-size: 13px; }
.version-more :deep(.anchored-trigger) > span { width: 15px; height: 15px; }
.version-more :deep(.panel-option) > span { flex: none; width: 15px; height: 15px; }
@media (max-width: 700px) {
  .version-layout { grid-template-columns: minmax(0, 1fr); height: auto; }
  .version-panel { flex: none; height: min(70dvh, 760px); }
  .version-layout nav { max-height: 240px; }
  .managed-dialog .version-row, .managed-dialog .version-tabs button, .version-more :deep(.anchored-trigger), .version-more :deep(.panel-option) { min-height: 44px; }
  .version-compared { flex-basis: 100%; margin: 4px 0 8px; }
}
</style>
