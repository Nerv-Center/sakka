<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, useId, watch } from 'vue'
import { useModalDialog } from '../../composables/useModalDialog'
import { useWritingEditorI18n } from '../../composables/useWritingEditorI18n'
import { MediaUploadError, serverDetailReason, type EditorMediaOperations, type MediaItem, type UploadUsageFigure } from '../../editor/visual/editor-host'
import { formatFileSize } from '../../utils/file-size'
import { formatSize, formatSizeDown } from '../media/media-file'
import UploadUsageMeter from '../media/UploadUsageMeter.vue'
import SegmentedControl from '../ui/SegmentedControl.vue'
import EmptyState from '../ui/EmptyState.vue'
import ErrorBanner from '../ui/ErrorBanner.vue'
import LoadingPlaceholder from '../ui/LoadingPlaceholder.vue'

const props = defineProps<{ media: EditorMediaOperations; usedNames: readonly string[]; title: string; confirmLabel: string }>()
const emit = defineEmits<{ insert: [item: MediaItem]; close: [] }>()
const { t, locale } = useWritingEditorI18n()
const ACCEPT = 'image/png,image/jpeg,image/gif,image/webp,image/avif,image/svg+xml'
const titleId = useId()
const dialog = ref<HTMLDialogElement | null>(null), fileInput = ref<HTMLInputElement>(), searchInput = ref<HTMLInputElement>()
const listed = shallowRef<MediaItem[]>([]), uploaded = shallowRef<MediaItem[]>([])
const state = ref<'loading' | 'failed' | 'ready'>('loading')
const filter = ref<'post' | 'all'>('all'), search = ref(''), selectedName = ref<string>()
const upload = ref<{ name: string; loaded: number; total: number }>(), uploadError = ref('')
const usage = shallowRef<UploadUsageFigure>()
const controller = new AbortController()
let usageLoads = 0

/** Uploads first, each replacing a listed file of the same name; otherwise the order `list` gave. */
const items = computed(() => [...uploaded.value, ...listed.value.filter(item => !uploaded.value.some(added => added.name === item.name))])
const used = computed(() => new Set(props.usedNames))
const inPost = computed(() => items.value.filter(item => used.value.has(item.name)))
const label = (name: string) => name.slice(name.lastIndexOf('/') + 1)
const shown = computed(() => {
  const query = search.value.trim().toLowerCase()
  return (filter.value === 'post' ? inPost.value : items.value).filter(item => label(item.name).toLowerCase().includes(query))
})
const selected = computed(() => shown.value.find(item => item.name === selectedName.value))
const filters = computed(() => [
  { value: 'post', label: t('imageDialog.thisPost', { n: inPost.value.length }) },
  { value: 'all', label: t('imageDialog.allMedia', { n: items.value.length }) },
])
watch(shown, () => { if (!selected.value) selectedName.value = undefined })
const usageText = computed(() => usage.value
  ? t(usage.value.scope === 'account' ? 'imageDialog.usage.yours' : 'imageDialog.usage.site', { used: formatSizeDown(usage.value.used), limit: formatSize(usage.value.limit) })
  : '')

/** The upload usage, when the host reports one; a failed load hides the line, and a load that finishes after a newer one is ignored. */
async function loadUsage() {
  if (!props.media.uploadUsage) return
  const load = ++usageLoads
  let next: UploadUsageFigure | undefined
  try { next = await props.media.uploadUsage(controller.signal) } catch { next = undefined }
  if (load === usageLoads) usage.value = next
}

async function load() {
  state.value = 'loading'
  try {
    listed.value = await props.media.list('image', controller.signal)
    state.value = 'ready'
  } catch {
    if (!controller.signal.aborted) state.value = 'failed'
  }
}
function chooseFile() { fileInput.value?.click() }
async function uploadFile(event: Event) {
  const input = event.target as HTMLInputElement, file = input.files?.[0]
  input.value = ''
  if (!file || upload.value) return
  uploadError.value = ''
  upload.value = { name: file.name, loaded: 0, total: file.size }
  try {
    const item = await props.media.upload({ file, name: file.name, onProgress: (loaded, total) => { if (upload.value) upload.value = { ...upload.value, loaded, total } } }, controller.signal)
    uploaded.value = [item, ...uploaded.value.filter(added => added.name !== item.name)]
    filter.value = 'all'; search.value = ''; selectedName.value = item.name
  } catch (error) {
    // An abort is the dialog closing, and a cancel says nothing. A failure the host did not classify reads as a server error.
    if (!controller.signal.aborted) uploadError.value = failure(error)
  } finally {
    upload.value = undefined
    // A closed dialog loads nothing more.
    if (!controller.signal.aborted) void loadUsage()
  }
}
/** A limit refusal as the server wrote it; any other failure with its reason. */
function failure(error: unknown): string {
  if (error instanceof MediaUploadError && error.code === 'over_limit' && error.detail) return error.detail
  return t('upload.failed', { reason: error instanceof MediaUploadError ? reason(error) : t('upload.reason.server') })
}
function reason(error: MediaUploadError): string {
  return error.code === 'server' && error.detail ? serverDetailReason(error.detail) : t(`upload.reason.${error.code}`)
}
const reading = ref(false)
/** Inserts the selected file with the library's alt text and caption when the host reads them; a failed read inserts it without them. */
async function insert() {
  const item = selected.value
  if (!item || upload.value || reading.value) return
  if (!props.media.details) { emit('insert', item); return }
  reading.value = true
  let details: { alt: string; caption: string } | undefined
  try { details = await props.media.details(item.name, controller.signal) } catch { /* inserted without them */ }
  reading.value = false
  // A closed dialog inserts nothing.
  if (!controller.signal.aborted) emit('insert', details ? { ...item, ...details } : item)
}

// Open while mounted; Escape closes it, a backdrop click does not.
useModalDialog(dialog, () => emit('close'), () => ({ closeOnBackdrop: false, initialFocus: searchInput.value }))
onMounted(() => { void load(); void loadUsage() })
onBeforeUnmount(() => { controller.abort() })
</script>

<template>
  <dialog ref="dialog" class="insert-image-dialog" :aria-labelledby="titleId">
    <div class="modal-heading">
      <h2 :id="titleId">{{ title }}</h2>
      <button type="button" class="close-button" :aria-label="t('imageDialog.close')" @click="emit('close')"><span class="i-carbon-close" aria-hidden="true"></span></button>
    </div>
    <div v-if="usage" class="upload-usage">
      <div class="upload-usage-text">{{ usageText }}</div>
      <UploadUsageMeter class="upload-usage-meter" :used="usage.used" :limit="usage.limit" :label="usageText" />
    </div>
    <div class="pickbar">
      <label class="search-field"><span class="i-carbon-search" aria-hidden="true"></span><input ref="searchInput" v-model="search" type="search" :placeholder="t('imageDialog.search')" :aria-label="t('imageDialog.search')"></label>
      <SegmentedControl v-model="filter" :options="filters" :aria-label="t('imageDialog.filter')" />
      <span class="grow"></span>
      <button v-if="state === 'ready' && items.length" type="button" :disabled="!!upload" @click="chooseFile"><span class="i-carbon-upload" aria-hidden="true"></span>{{ t('imageDialog.upload') }}</button>
      <input ref="fileInput" class="file-input" type="file" :accept="ACCEPT" tabindex="-1" aria-hidden="true" @change="uploadFile">
    </div>
    <div v-if="upload" class="upload-row"><span class="upload-name">{{ upload.name }}</span><progress :value="upload.loaded" :max="upload.total" :aria-label="upload.name"></progress></div>
    <ErrorBanner v-if="uploadError" class="dialog-banner" :message="uploadError" :dismissible="false" />
    <LoadingPlaceholder v-if="state === 'loading'" spinner :text="t('imageDialog.loading')" />
    <div v-else-if="state === 'failed'" class="load-failed">
      <ErrorBanner class="dialog-banner" :message="t('imageDialog.loadFailed')" :dismissible="false" />
      <button type="button" @click="load">{{ t('imageDialog.retry') }}</button>
    </div>
    <EmptyState v-else-if="!items.length" icon="i-carbon-image">
      {{ t('imageDialog.empty') }}
      <button type="button" class="empty-upload" :disabled="!!upload" @click="chooseFile"><span class="i-carbon-upload" aria-hidden="true"></span>{{ t('imageDialog.upload') }}</button>
    </EmptyState>
    <EmptyState v-else-if="!shown.length" compact>{{ t('imageDialog.noMatches') }}</EmptyState>
    <div v-else class="image-grid">
      <button v-for="item in shown" :key="item.name" type="button" class="image-card" :aria-pressed="item.name === selectedName" :title="item.name" @click="selectedName = item.name">
        <span class="image-frame"><img :src="item.url" alt="" loading="lazy"></span>
        <span class="image-name">{{ label(item.name) }}</span>
        <span class="image-size">{{ formatFileSize(item.size, locale) }}</span>
      </button>
    </div>
    <div class="modal-actions">
      <button type="button" @click="emit('close')">{{ t('imageDialog.cancel') }}</button>
      <button type="button" class="primary" :disabled="!selected || !!upload || reading" @click="insert">{{ confirmLabel }}</button>
    </div>
  </dialog>
</template>

<style scoped>
.insert-image-dialog { box-sizing: border-box; width: calc(100% - 32px); max-width: 1000px; max-height: calc(100dvh - 40px); margin: auto; overflow: auto; padding: 26px; border: 1px solid var(--admin-control-border); border-radius: 8px; background: var(--admin-surface); color: var(--admin-fg); box-shadow: 0 22px 90px #0004; font: 13px/1.5 ui-sans-serif, system-ui, sans-serif; }
.insert-image-dialog::backdrop { background: rgb(7 16 30 / .55); }
.modal-heading { display: flex; justify-content: space-between; align-items: center; gap: 12px; margin-bottom: 20px; }
h2 { margin: 0; font: 600 23px/1.25 var(--admin-font-display); letter-spacing: -.01em; }
button { display: inline-flex; align-items: center; justify-content: center; gap: 8px; min-height: 38px; padding: 7px 15px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; cursor: pointer; }
button:disabled { opacity: .55; cursor: default; }
button:focus-visible, input:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
button span[class^='i-'] { display: inline-block; width: 16px; height: 16px; }
.close-button { display: grid; place-items: center; width: 38px; height: 38px; padding: 0; border: 0; background: transparent; color: var(--admin-muted); }
.close-button span[class^='i-'] { width: 20px; height: 20px; }
.close-button:hover { background: var(--admin-accent-soft); }
.upload-usage { max-width: 360px; margin-bottom: 14px; }
.upload-usage-text { margin-bottom: 4px; color: var(--admin-fg); font-size: 13px; }
.upload-usage-meter { height: 6px; }
.pickbar { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
.pickbar .grow { flex: 1; }
.search-field { display: flex; align-items: center; gap: 8px; box-sizing: border-box; width: 260px; max-width: 100%; min-height: 40px; padding: 0 11px; border: 1px solid var(--admin-control-border); border-radius: 4px; background: var(--admin-bg); color: var(--admin-muted); }
.search-field:focus-within { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.search-field span { flex: none; width: 16px; height: 16px; }
.search-field input { flex: 1; min-width: 0; padding: 9px 0; border: 0; background: transparent; color: var(--admin-fg); font: inherit; outline: none; }
.file-input { display: none; }
.upload-row { display: flex; align-items: center; gap: 12px; margin-top: 14px; font-size: 12px; }
.upload-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.upload-row progress { flex: 1; height: 6px; accent-color: var(--admin-accent); }
.dialog-banner { margin: 14px 0 0; }
.load-failed { display: flex; flex-direction: column; align-items: flex-start; gap: 10px; }
.image-grid { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 12px; margin-top: 16px; }
.image-card { display: flex; flex-direction: column; align-items: stretch; min-width: 0; min-height: 0; padding: 0; overflow: hidden; border: 1px solid var(--admin-border); border-radius: 8px; background: var(--admin-surface); text-align: left; }
.image-card:hover { border-color: var(--admin-control-border); }
.image-card[aria-pressed='true'] { border-color: var(--admin-accent); box-shadow: 0 0 0 1px var(--admin-accent); }
.image-frame { display: block; aspect-ratio: 4 / 3; background: var(--admin-bg); }
.image-frame img { display: block; width: 100%; height: 100%; object-fit: cover; }
.image-name { padding: 7px 9px; overflow: hidden; font-size: 12px; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
.image-size { margin-top: -6px; padding: 0 9px 8px; color: var(--admin-muted); font-size: 10px; }
.modal-actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 24px; padding-top: 18px; border-top: 1px solid var(--admin-border); }
.primary { border-color: var(--admin-accent); background: var(--admin-accent); color: var(--admin-accent-fg); }
@media (max-width: 700px) {
  .insert-image-dialog { padding: 20px; }
  .image-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .search-field { width: 100%; }
  button, .close-button { min-height: 44px; }
  .close-button { width: 44px; height: 44px; }
}
</style>
