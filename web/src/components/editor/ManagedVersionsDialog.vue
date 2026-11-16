<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'
import { downloadDocumentRevision, getDocumentHistory, getDocumentRevision, getRevisionDocument, type RevisionRecord, type RevisionSummary } from '../../api/post-documents'
import { createSourceSession } from '../../editor/visual/source-session'
import { createDocumentPreview } from '../../composables/visual-post/preview'
import { toErrorMessage } from '../../utils/error'
import { usePostPageI18n } from '../../composables/usePostPageI18n'
import ManagedEditorDialog from './ManagedEditorDialog.vue'
const props = defineProps<{ postId: string; space: string; busy?: boolean }>()
const emit = defineEmits<{ close: []; restore: [revision: string] }>()
const { t } = usePostPageI18n()
class OrderError extends Error {}
const fail = (reason: unknown) => reason instanceof OrderError ? {} : { detail: toErrorMessage(reason) }
const entries = ref<RevisionSummary[]>([]), selected = ref(''), record = shallowRef<RevisionRecord>(), loading = ref(true), error = ref<{ detail?: string } | null>(null), view = ref<'source' | 'preview'>('source')
const preview = shallowRef<ReturnType<typeof createDocumentPreview>>()
const loadingOlder = ref(false), hasMore = ref(false)
let epoch = 0, listEpoch = 0, disposed = false
async function load() {
  const current = ++listEpoch
  loading.value = true; error.value = null; loadingOlder.value = false; hasMore.value = false
  try {
    const next = await getDocumentHistory(props.postId)
    if (disposed || current !== listEpoch) return
    entries.value = next; hasMore.value = next.length === 50
    if (next[0]) await select(next[0].revision)
  } catch (reason) { if (!disposed && current === listEpoch) error.value = fail(reason) }
  finally { if (!disposed && current === listEpoch) loading.value = false }
}
async function loadOlder(event: Event) {
  const list = event.currentTarget as HTMLElement
  const horizontal = list.scrollWidth > list.clientWidth && list.scrollHeight <= list.clientHeight + 1
  const remaining = horizontal ? list.scrollWidth - list.scrollLeft - list.clientWidth : list.scrollHeight - list.scrollTop - list.clientHeight
  if (disposed || loadingOlder.value || !hasMore.value || remaining > 80) return
  const before = entries.value.at(-1)?.revision, current = listEpoch
  if (!before) return
  loadingOlder.value = true
  try {
    const next = await getDocumentHistory(props.postId, before)
    if (disposed || current !== listEpoch) return
    let previous = BigInt(before)
    for (const item of next) {
      const revision = BigInt(item.revision)
      if (revision >= previous) throw new OrderError()
      previous = revision
    }
    entries.value = [...entries.value, ...next]; hasMore.value = next.length === 50
  } catch (reason) { if (!disposed && current === listEpoch) error.value = fail(reason) }
  finally { if (!disposed && current === listEpoch) loadingOlder.value = false }
}
async function select(revision: string) {
  const current = ++epoch; selected.value = revision; record.value = undefined; error.value = null; loading.value = true
  preview.value?.dispose(); preview.value = undefined
  try {
    const [source, document] = await Promise.all([getDocumentRevision(props.postId, revision), getRevisionDocument(props.postId, revision)])
    if (disposed || current !== epoch) return
    record.value = source
    preview.value = createDocumentPreview({ session: createSourceSession(document), space: props.space, target: () => ({ kind: 'post', postId: props.postId }) })
    if (view.value === 'preview') await preview.value.compile()
  } catch (reason) { if (!disposed && current === epoch) error.value = fail(reason) }
  finally { if (!disposed && current === epoch) loading.value = false }
}
async function showPreview() { view.value = 'preview'; await preview.value?.compile() }
async function download(format: 'source' | 'bundle') {
  const revision = selected.value
  if (!revision) return
  try {
    const blob = await downloadDocumentRevision(props.postId, revision, format)
    if (disposed) return
    const url = URL.createObjectURL(blob), anchor = document.createElement('a')
    anchor.href = url; anchor.download = `article-${revision}.${format === 'source' ? 'typ' : 'json'}`; anchor.click(); setTimeout(() => URL.revokeObjectURL(url), 1000)
  } catch (reason) { if (!disposed) error.value = fail(reason) }
}
onMounted(load)
onBeforeUnmount(() => { disposed = true; epoch++; preview.value?.dispose() })
</script>
<template>
  <ManagedEditorDialog :title="t('versions.title')" :close-label="t('dialog.close', { title: t('versions.title').toLowerCase() })" wide @close="emit('close')">
    <p v-if="error" class="field-error" role="alert">{{ error.detail ?? t('versions.loadFailed') }} <button @click="load">{{ t('versions.retry') }}</button></p>
    <div class="version-layout" :aria-busy="loading">
      <nav :aria-label="t('versions.list')" :aria-busy="loadingOlder" @scroll="loadOlder"><p v-if="!entries.length">{{ loading ? t('versions.loadingList') : t('versions.none') }}</p><button v-for="entry in entries" :key="entry.revision" :aria-current="selected === entry.revision ? 'true' : undefined" @click="select(entry.revision)"><strong>{{ t('versions.version', { revision: entry.revision }) }}</strong><span>{{ new Date(entry.createdAt * 1000).toLocaleString() }}</span></button></nav>
      <section class="version-content">
        <div class="version-view"><button :aria-pressed="view === 'source'" @click="view = 'source'">{{ t('versions.source') }}</button><button :aria-pressed="view === 'preview'" :disabled="!record" @click="showPreview">{{ t('versions.preview') }}</button></div>
        <p v-if="loading" role="status">{{ t('versions.loading') }}</p>
        <pre v-else-if="view === 'source' && record" tabindex="0" :aria-label="t('versions.savedSource')">{{ record.rawPost }}</pre>
        <template v-else-if="preview">
          <p v-if="preview.state.value.status === 'loading'" role="status">{{ t('versions.compiling') }}</p>
          <p v-if="preview.state.value.status === 'error'" class="field-error" role="alert">{{ t('versions.previewFailed') }} <button @click="preview.compile">{{ t('versions.retry') }}</button></p>
          <iframe v-if="preview.html.value" :title="t('versions.previewTitle')" sandbox="" referrerpolicy="no-referrer" :srcdoc="preview.html.value"></iframe>
        </template>
      </section>
    </div>
    <div class="modal-actions"><button :disabled="!record" @click="download('source')">{{ t('versions.downloadTypst') }}</button><button :disabled="!record" @click="download('bundle')">{{ t('versions.downloadBundle') }}</button><button class="primary" :disabled="!record || busy" @click="emit('restore', selected)">{{ t('versions.restore') }}</button></div>
  </ManagedEditorDialog>
</template>
<style scoped>
.version-layout { display: grid; grid-template-columns: 200px minmax(0, 1fr); gap: 20px; min-height: 380px; }
.version-layout nav { display: flex; flex-direction: column; gap: 6px; overflow: auto; max-height: 500px; }
.version-layout nav button { display: grid; gap: 4px; text-align: left; }
.version-layout nav button[aria-current='true'] { border-color: var(--admin-accent); }
.version-layout nav span { color: var(--admin-muted); font-size: 11px; }
.version-content { min-width: 0; }
.version-view { display: flex; gap: 6px; margin-bottom: 12px; }
.version-view button[aria-pressed='true'] { border-color: var(--admin-accent); }
pre { max-height: 420px; min-height: 300px; overflow: auto; padding: 12px; background: var(--admin-bg); border: 1px solid var(--admin-border); font: 12px/1.6 ui-monospace, monospace; }
iframe { width: 100%; height: 420px; border: 1px solid var(--admin-border); background: var(--admin-surface); }
@media (max-width: 700px) { .version-layout { grid-template-columns: minmax(0, 1fr); } .version-layout nav { flex-direction: row; max-height: 100px; } .version-layout nav button { min-width: 170px; } }
</style>