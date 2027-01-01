<script setup lang="ts">
import { ref, computed, watch, onMounted, onUnmounted, useId } from 'vue'
import { listAdminMedia, getMediaUsage, deleteMedia, bulkDeleteMedia, downloadMediaZip, bulkMoveMedia, setMediaVisibility } from '@/api/media'
import { listSpaces } from '@/api/client'
import type { AdminMediaEntry, EncodingBatchResponse, MediaUsage, SpaceInfo, MediaConfigResponse } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import EncodeMediaModal from '@/components/encoding/EncodeMediaModal.vue'
import MediaCard from '@/components/media/MediaCard.vue'
import MediaBulkBar from '@/components/media/MediaBulkBar.vue'
import MediaDetailPanel from '@/components/media/MediaDetailPanel.vue'
import MediaPreviewModal from '@/components/media/MediaPreviewModal.vue'
import MediaPageDialogs from '@/components/media/MediaPageDialogs.vue'
import UploadUsageLine from '@/components/media/UploadUsageLine.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import { useMediaUsageFilter } from '@/composables/useMediaUsageFilter'
import { usePageLoad } from '@/composables/usePageLoad'
import { classifyMedia, type MediaCategory } from '@/utils/mediaTypes'
import { formatSize, isSystemFile } from '@/components/media/media-file'
import { toErrorMessage } from '@/utils/error'
import { useI18n } from 'vue-i18n'
import mediaMessages from '@/i18n/locales/media-page.en.json'
import { isModalDialogOpen } from '@/utils/modal-dialog'
import { useMediaPageUpload } from './useMediaPageUpload'

const { t } = useI18n()
const { t: mediaText } = useI18n<{ message: typeof mediaMessages }, 'en'>({ useScope: 'local', messages: { en: mediaMessages } })

const files = ref<AdminMediaEntry[]>([])
const error = ref('')

// Filters
const search = ref('')
const showSystem = ref(false)
const activeType = ref<MediaCategory | 'all'>('all')
const sortBy = ref<'date' | 'name' | 'size'>('date')
const sortAsc = ref(false)

// Space filter
const spaces = ref<SpaceInfo[]>([])
const spacesLoaded = ref(false)
const activeSpace = ref<string>('all') // 'all', 'shared', or a space slug
const uploadSpace = ref<string>('') // space to upload into (empty = shared/root)
const mediaConfig = ref<MediaConfigResponse | null>(null)
const hasMultipleBackends = computed(() => (mediaConfig.value?.backends.length ?? 0) > 1)
const activeBackend = ref<string>('all')
watch(mediaConfig, config => {
  if (config && activeBackend.value !== 'all' && !config.backends.some(b => b.name === activeBackend.value)) {
    activeBackend.value = 'all'
  }
})
const spaceSearchQuery = ref('')
const spaceDropdownOpen = ref(false)

// Upload state
const usageLine = ref<InstanceType<typeof UploadUsageLine> | null>(null)
const uploadBackendId = useId()
const {
  settingsForbidden, loadInitialDestinations,
  showUpload, uploading, fileInputRef, uploadBackends, uploadBackend, effectiveDefault, isS3, privateToS3,
  canUpload, showBackendPicker, defaultChanged, dragging, refreshingDestinations, refreshFailed,
  onDragEnter, onDragLeave, onDrop, triggerFileInput, handleFileSelect,
} = useMediaPageUpload(mediaConfig, error, uploadTargetSpace, {
  isPrivate: () => uploadTargetInfo()?.visibility === 'private',
  storage: () => uploadTargetInfo()?.backend_name,
  reload: async () => { spaces.value = await listSpaces() },
}, reloadAfterUpload, () => { void usageLine.value?.reload() })

// Selection
const selected = ref<AdminMediaEntry | null>(null)
const showEncodeModal = ref(false)
const encodeQueued = ref(false)
const encodeFilenames = computed(() => bulkMode.value
  ? [...bulkSelected.value]
  : selected.value ? [selected.value.filename] : [])

function openEncode() {
  encodeQueued.value = false
  showEncodeModal.value = true
}

function handleQueued(results: EncodingBatchResponse['results']) {
  // A retry only reports the retried files. Keep any earlier acceptance.
  if (results.some(result => result.job_id != null && !result.error)) encodeQueued.value = true
}

function closeEncode() {
  showEncodeModal.value = false
  if (encodeQueued.value) {
    selected.value = null
    deselectAll()
  }
}

// Usage
const usage = ref<MediaUsage[]>([])
const usageLoading = ref(false)
const showUsageModal = ref(false)
const { post: usagePost, notUsed, postOptions, loadPostOptions, apply: applyUsageFilter } = useMediaUsageFilter(activeSpace, error)
const postSelectOptions = computed(() => [{ value: '', label: t('media.usage.allPosts') }, ...postOptions.value])

// Preview modal
const showPreview = ref(false)

// Delete
const confirmDelete = ref(false)
const deleting = ref(false)

// Bulk select
const bulkSelected = ref(new Set<string>())
const confirmBulkDelete = ref(false)
const bulkDeleting = ref(false)
const bulkDownloading = ref(false)
const lastClickedIndex = ref(-1)
const selectMode = ref(false)

const bulkMoving = ref(false)
const showBulkMoveModal = ref(false)
const bulkMoveTarget = ref('')
// Shown in the open move dialog, which covers the page's own message.
const moveError = ref('')

const bulkMode = computed(() => bulkSelected.value.size > 0)

// Single-file move
const showSingleMoveModal = ref(false)
const singleMoveTarget = ref('')
watch([showBulkMoveModal, showSingleMoveModal], () => { moveError.value = '' })
async function executeSingleMove() {
  if (!selected.value) return
  bulkMoving.value = true
  error.value = moveError.value = ''
  try {
    await bulkMoveMedia([selected.value.filename], singleMoveTarget.value)
    files.value = await listAdminMedia()
    selected.value = null
    showSingleMoveModal.value = false
  } catch (e: unknown) {
    moveError.value = toErrorMessage(e, 'Could not move the files. Try again.')
  } finally {
    bulkMoving.value = false
  }
}

const { loading } = usePageLoad(async () => {
  const results = await Promise.allSettled([
    listAdminMedia().then(mediaList => { files.value = mediaList }),
    listSpaces().then(spaceList => {
      spaces.value = spaceList
      spacesLoaded.value = true
    }),
    loadInitialDestinations(),
  ])
  const failed = results.find(result => result.status === 'rejected')
  if (failed) throw failed.reason
}, error)

// Sync upload space when switching space tabs
watch(activeSpace, (space) => {
  if (space !== 'all' && space !== 'shared') {
    uploadSpace.value = space
  } else {
    uploadSpace.value = ''
  }
})

// Fetch usage when selection changes
watch(selected, async (file) => {
  usage.value = []
  if (!file) return
  usageLoading.value = true
  try {
    usage.value = await getMediaUsage(file.filename)
  } catch {
    // Non-critical — just show empty
  } finally {
    usageLoading.value = false
  }
})

// Derive space info from actual files
function fileSpace(filename: string): string {
  if (isSystemFile(filename)) return '_system'
  const slash = filename.indexOf('/')
  if (slash > 0) return filename.substring(0, slash)
  return 'shared'
}

const spaceTabs = computed(() => {
  const counts = new Map<string, { count: number; size: number }>()
  for (const f of files.value) {
    if (isSystemFile(f.filename)) continue
    const sp = fileSpace(f.filename)
    const entry = counts.get(sp) || { count: 0, size: 0 }
    entry.count++
    entry.size += f.size
    counts.set(sp, entry)
  }
  const userFiles = files.value.filter(f => !isSystemFile(f.filename))
  const totalSize = userFiles.reduce((sum, f) => sum + f.size, 0)
  const tabs: { key: string; label: string; count: number; size: number }[] = [
    { key: 'all', label: 'All', count: userFiles.length, size: totalSize },
  ]
  if (counts.has('shared')) {
    const s = counts.get('shared')!
    tabs.push({ key: 'shared', label: 'Shared', count: s.count, size: s.size })
  }
  const spaceKeys = [...counts.keys()].filter(k => k !== 'shared').sort()
  for (const key of spaceKeys) {
    const space = spaces.value.find(s => s.slug === key)
    const s = counts.get(key)!
    tabs.push({ key, label: space?.name || key, count: s.count, size: s.size })
  }
  return tabs
})

// Threshold: show tabs when ≤ 8, dropdown when more
const SPACE_TAB_LIMIT = 8
const useSpaceDropdown = computed(() => spaceTabs.value.length > SPACE_TAB_LIMIT)

const activeSpaceLabel = computed(() => {
  const tab = spaceTabs.value.find(t => t.key === activeSpace.value)
  return tab?.label ?? 'All'
})

const filteredSpaceTabs = computed(() => {
  if (!spaceSearchQuery.value) return spaceTabs.value
  const q = spaceSearchQuery.value.toLowerCase()
  return spaceTabs.value.filter(t => t.label.toLowerCase().includes(q))
})

function selectSpace(key: string) {
  activeSpace.value = key
  spaceDropdownOpen.value = false
  spaceSearchQuery.value = ''
}

function closeSpaceDropdown() {
  spaceDropdownOpen.value = false
  spaceSearchQuery.value = ''
}

// System file count (always computed from full list)
const systemCount = computed(() =>
  files.value.filter(f => isSystemFile(f.filename)).length
)

// Type counts — exclude system files
const typeCounts = computed(() => {
  const userFiles = files.value.filter(f => !isSystemFile(f.filename))
  const counts: Record<string, number> = { all: userFiles.length }
  for (const f of userFiles) {
    const cat = classifyMedia(f.filename)
    counts[cat] = (counts[cat] || 0) + 1
  }
  return counts
})

// Backend counts (for filter pills + storage breakdown)
const backendCounts = computed(() => {
  const counts: Record<string, { count: number; size: number }> = {}
  for (const f of files.value) {
    if (!counts[f.backend]) counts[f.backend] = { count: 0, size: 0 }
    counts[f.backend]!.count++
    counts[f.backend]!.size += f.size
  }
  return counts
})

// Storage summary line

const typeFilters = computed(() => {
  const labels: [MediaCategory | 'all', string][] = [
    ['all', 'All'],
    ['image', 'Images'],
    ['video', 'Video'],
    ['audio', 'Audio'],
    ['document', 'Docs'],
    ['font', 'Fonts'],
    ['archive', 'Archives'],
    ['other', 'Other'],
  ]
  return labels
    .filter(([key]) => (typeCounts.value[key] ?? 0) > 0)
    .map(([key, label]) => ({ key, label, count: typeCounts.value[key] }))
})

// Files under the system-file, space and type filters
const scopedFiles = computed(() => {
  let result = files.value
  if (!showSystem.value) result = result.filter(f => !isSystemFile(f.filename))
  if (activeSpace.value !== 'all') result = result.filter(f => fileSpace(f.filename) === activeSpace.value)
  if (activeType.value !== 'all') result = result.filter(f => classifyMedia(f.filename) === activeType.value)
  return result
})
const notUsedCount = computed(() => scopedFiles.value.filter(f => f.used_in?.count === 0).length)

const filteredFiles = computed(() => {
  let result = applyUsageFilter(scopedFiles.value)

  // Backend filter
  if (activeBackend.value !== 'all') {
    result = result.filter(f => f.backend === activeBackend.value)
  }

  // Search
  if (search.value) {
    const q = search.value.toLowerCase()
    result = result.filter(f => f.filename.toLowerCase().includes(q))
  }

  // Sort
  const sorted = [...result]
  const dir = sortAsc.value ? 1 : -1
  switch (sortBy.value) {
    case 'name':
      sorted.sort((a, b) => dir * a.filename.localeCompare(b.filename))
      break
    case 'size':
      sorted.sort((a, b) => dir * (a.size - b.size))
      break
    case 'date':
    default:
      sorted.sort((a, b) => dir * (a.uploaded_at - b.uploaded_at))
      break
  }

  return sorted
})

// Preview
function openPreview() {
  showPreview.value = true
}

function selectFile(file: AdminMediaEntry, e: MouseEvent) {
  const idx = filteredFiles.value.findIndex(f => f.filename === file.filename)

  if (e.ctrlKey || e.metaKey) {
    // Ctrl+Click: enter select mode + toggle this file
    selectMode.value = true
    const next = new Set(bulkSelected.value)
    if (next.has(file.filename)) {
      next.delete(file.filename)
    } else {
      next.add(file.filename)
    }
    bulkSelected.value = next
    lastClickedIndex.value = idx
    selected.value = null
  } else if (e.shiftKey && lastClickedIndex.value >= 0) {
    // Shift+Click: range select
    selectMode.value = true
    const start = Math.min(lastClickedIndex.value, idx)
    const end = Math.max(lastClickedIndex.value, idx)
    const next = new Set(bulkSelected.value)
    for (let i = start; i <= end; i++) {
      next.add(filteredFiles.value[i]!.filename)
    }
    bulkSelected.value = next
    selected.value = null
  } else if (selectMode.value) {
    // In select mode: plain click toggles selection
    const next = new Set(bulkSelected.value)
    if (next.has(file.filename)) {
      next.delete(file.filename)
    } else {
      next.add(file.filename)
    }
    bulkSelected.value = next
    lastClickedIndex.value = idx
  } else {
    // Normal mode: inspect single file (detail panel)
    selected.value = selected.value?.filename === file.filename ? null : file
    lastClickedIndex.value = idx
  }
}

function openUsage(file: AdminMediaEntry) {
  selected.value = file
  lastClickedIndex.value = filteredFiles.value.findIndex(f => f.filename === file.filename)
  showUsageModal.value = true
}

function toggleSort(field: 'date' | 'name' | 'size') {
  if (sortBy.value === field) {
    sortAsc.value = !sortAsc.value
  } else {
    sortBy.value = field
    sortAsc.value = field === 'name'
  }
}

/** A null result blocks uploads until the space list is available. Undefined means shared storage. */
function uploadTargetSpace(): string | undefined | null {
  if (!spacesLoaded.value) return null
  if (uploadSpace.value) return uploadSpace.value
  if (activeSpace.value !== 'all' && activeSpace.value !== 'shared') return activeSpace.value
  return undefined
}

function storageLabel(name: string): string {
  return isS3(name) ? mediaText('mediaPage.s3Name', { name }) : name
}

function uploadTargetInfo(): SpaceInfo | undefined {
  const target = uploadTargetSpace()
  return spaces.value.find(space => space.slug === target)
}

/** Files before a refused one in the same batch are stored, so the list reloads either way. */
async function reloadAfterUpload() {
  try {
    files.value = await listAdminMedia()
  } catch (e: unknown) {
    error.value ||= toErrorMessage(e, 'Could not upload the files. Try again.')
  }
}

async function executeDelete() {
  if (!selected.value) return
  deleting.value = true
  try {
    await deleteMedia(selected.value.filename)
    files.value = files.value.filter(f => f.filename !== selected.value!.filename)
    bulkSelected.value.delete(selected.value.filename)
    selected.value = null
    confirmDelete.value = false
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not delete the file. Try again.')
  } finally {
    deleting.value = false
  }
}

// Bulk select
function toggleBulkSelect(filename: string, e: Event) {
  e.stopPropagation()
  const next = new Set(bulkSelected.value)
  if (next.has(filename)) {
    next.delete(filename)
  } else {
    next.add(filename)
  }
  bulkSelected.value = next
  // Clear single selection when toggling bulk
  if (next.size > 0) selected.value = null
}

function selectAllVisible() {
  const next = new Set(bulkSelected.value)
  for (const f of filteredFiles.value) next.add(f.filename)
  bulkSelected.value = next
  selected.value = null
}

function deselectAll() {
  bulkSelected.value = new Set()
  lastClickedIndex.value = -1
  selectMode.value = false
}

function toggleSelectMode() {
  selectMode.value = !selectMode.value
  if (!selectMode.value) {
    bulkSelected.value = new Set()
    lastClickedIndex.value = -1
  }
}

async function executeBulkDelete() {
  bulkDeleting.value = true
  error.value = ''
  try {
    const filenames = [...bulkSelected.value]
    const result = await bulkDeleteMedia(filenames)
    const deletedSet = new Set(result.deleted)
    files.value = files.value.filter(f => !deletedSet.has(f.filename))
    if (selected.value && deletedSet.has(selected.value.filename)) {
      selected.value = null
    }
    bulkSelected.value = new Set()
    selectMode.value = false
    confirmBulkDelete.value = false
    if (result.failed.length > 0) {
      error.value = `${result.deleted.length} deleted, ${result.failed.length} failed: ${result.failed[0]!.error}`
    }
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not delete the files. Try again.')
    try { files.value = await listAdminMedia() } catch { /* the error above stays shown */ }
  } finally {
    bulkDeleting.value = false
  }
}

async function executeBulkMove() {
  bulkMoving.value = true
  error.value = moveError.value = ''
  try {
    const result = await bulkMoveMedia([...bulkSelected.value], bulkMoveTarget.value)
    // Re-fetch the full list to get updated filenames
    files.value = await listAdminMedia()
    bulkSelected.value = new Set()
    selectMode.value = false
    showBulkMoveModal.value = false
    if (result.db_sync_error) {
      // Files moved on disk but the DB update failed — the table is now out of
      // sync. Surface this distinctly; it needs a resync, not a retry.
      error.value = result.db_sync_error
    } else if (result.failed.length > 0) {
      error.value = `${result.moved.length} moved, ${result.failed.length} failed: ${result.failed[0]!.error}`
    }
  } catch (e: unknown) {
    moveError.value = toErrorMessage(e, 'Could not move the files. Try again.')
    try { files.value = await listAdminMedia() } catch { /* the error above stays shown */ }
  } finally {
    bulkMoving.value = false
  }
}

async function executeBulkDownload() {
  bulkDownloading.value = true
  error.value = ''
  try {
    await downloadMediaZip([...bulkSelected.value])
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not download the files. Try again.')
  } finally {
    bulkDownloading.value = false
  }
}

// Escape closes the innermost open thing: the space menu, then the selection.
// An open modal dialog, such as the preview, handles its own Escape.
function onKeyDown(e: KeyboardEvent) {
  if (e.key === 'Escape' && !isModalDialogOpen()) {
    if (spaceDropdownOpen.value) {
      closeSpaceDropdown()
    } else if (selectMode.value) {
      deselectAll()
    } else if (selected.value) {
      selected.value = null
    }
  }
}

async function onToggleVisibility(entry: AdminMediaEntry) {
  const oldValue = entry.is_private
  const newValue = !oldValue
  // Optimistic update for snappy UX.
  entry.is_private = newValue
  try {
    const res = await setMediaVisibility(entry.filename, newValue)
    entry.is_private = res.is_private
  } catch (e: unknown) {
    // Revert on error and surface to the user via the existing error banner.
    entry.is_private = oldValue
    error.value = toErrorMessage(e, t('media.private.saveFailed', { reason: '' }))
  }
}

onMounted(() => document.addEventListener('keydown', onKeyDown))
onUnmounted(() => document.removeEventListener('keydown', onKeyDown))

</script>

<template>
  <div
    class="flex-1 flex flex-col overflow-hidden"
    @dragenter="onDragEnter"
    @dragleave="onDragLeave"
    @dragover.prevent
    @drop="onDrop"
  >
    <!-- Drag-and-drop overlay -->
    <Transition name="fade">
      <div
        v-if="dragging"
        class="fixed inset-0 z-50 flex items-center justify-center bg-admin-accent-soft backdrop-blur-[2px] pointer-events-none"
      >
        <div class="bg-admin-surface rounded-xl shadow-lg px-8 py-6 text-center border-2 border-dashed border-admin-accent">
          <div class="i-carbon-upload block text-3xl text-admin-accent mx-auto mb-2"></div>
          <div class="text-sm font-medium text-admin-fg">
            Drop files to upload<template v-if="uploadTargetSpace()"> to <strong>{{ uploadTargetSpace() }}</strong></template>
          </div>
        </div>
      </div>
    </Transition>

    <PageHeader title="Media" :count="`${t('media.fileCount', { n: files.length })}, ${formatSize(files.reduce((s, f) => s + f.size, 0))}`">
      <template #actions>
        <button
          class="btn-primary flex items-center gap-1.5"
          @click="showUpload = !showUpload"
        >
          <div class="i-carbon-upload text-base"></div>
          Upload
        </button>
      </template>
    </PageHeader>

    <!-- Space tabs — fixed bar between header and content -->
    <template v-if="spaceTabs.length > 2">
      <!-- Tab mode (≤ 8 tabs) -->
      <div v-if="!useSpaceDropdown" class="flex gap-0 px-4 sm:px-8 bg-admin-surface border-b border-admin-border overflow-x-auto">
        <button
          v-for="tab in spaceTabs"
          :key="tab.key"
          class="px-4 py-2.5 text-xs font-medium transition-all cursor-pointer border-b-2 whitespace-nowrap flex items-center gap-1.5 bg-transparent border-t-0 border-x-0"
          :class="activeSpace === tab.key
            ? 'text-admin-accent border-admin-accent'
            : 'text-admin-muted border-transparent hover:text-admin-fg hover:border-admin-border'"
          @click="activeSpace = tab.key"
        >
          {{ tab.label }} <span class="text-[10px] opacity-50">{{ t('media.fileCount', { n: tab.count }) }}, {{ formatSize(tab.size) }}</span>
        </button>
      </div>

      <!-- Dropdown mode (> 8 tabs) -->
      <div v-else class="flex items-center gap-2 px-4 sm:px-8 py-2 bg-admin-surface border-b border-admin-border">
        <div class="relative w-64">
          <button
            class="w-full flex items-center justify-between px-3 py-2 text-sm border border-admin-border rounded-lg bg-admin-surface hover:border-admin-border transition-colors cursor-pointer"
            @click="spaceDropdownOpen = !spaceDropdownOpen"
          >
            <span class="font-medium text-admin-fg truncate">{{ activeSpaceLabel }}</span>
            <span class="text-[10px] text-admin-muted ml-2">{{ t('media.fileCount', { n: spaceTabs.find(tab => tab.key === activeSpace)?.count ?? 0 }) }}, {{ formatSize(spaceTabs.find(t => t.key === activeSpace)?.size ?? 0) }}</span>
            <div class="i-carbon-chevron-down text-sm text-admin-muted ml-2 shrink-0 transition-transform" :class="spaceDropdownOpen ? 'rotate-180' : ''"></div>
          </button>
          <Transition name="fade">
            <div v-if="spaceDropdownOpen" class="absolute z-30 mt-1 w-full bg-admin-surface border border-admin-border rounded-lg shadow-lg overflow-hidden">
              <div class="fixed inset-0 z-[-1]" @click="closeSpaceDropdown"></div>
              <div class="p-2 border-b border-admin-border">
                <input
                  v-model="spaceSearchQuery"
                  data-search
                  type="text"
                  placeholder="Search spaces..."
                  class="w-full px-2.5 py-1.5 text-sm border border-admin-border rounded-md outline-none focus:border-admin-accent"
                  @keydown.escape.stop="closeSpaceDropdown"
                >
              </div>
              <div class="max-h-60 overflow-y-auto py-1">
                <button
                  v-for="tab in filteredSpaceTabs"
                  :key="tab.key"
                  class="w-full flex items-center justify-between px-3 py-2 text-sm cursor-pointer transition-colors border-0 text-left"
                  :class="activeSpace === tab.key
                    ? 'bg-admin-accent-soft text-admin-accent-text font-medium'
                    : 'bg-transparent text-admin-fg hover:bg-admin-surface'"
                  @click="selectSpace(tab.key)"
                >
                  <span class="truncate">{{ tab.label }}</span>
                  <span class="text-[10px] text-admin-muted ml-2 shrink-0">{{ t('media.fileCount', { n: tab.count }) }}, {{ formatSize(tab.size) }}</span>
                </button>
                <EmptyState v-if="filteredSpaceTabs.length === 0" compact>No matching spaces.</EmptyState>
              </div>
            </div>
          </Transition>
        </div>
      </div>
    </template>

    <!-- Toolbar — consolidated single row -->
    <div class="flex items-center gap-3 px-4 sm:px-8 py-2.5 bg-admin-surface border-b border-admin-border flex-wrap">
      <input
        v-model="search"
        data-search
        type="text"
        placeholder="Search files..."
        class="input-base w-48"
      >
      <div class="flex gap-1">
        <button
          v-for="t in typeFilters"
          :key="t.key"
          class="px-2.5 py-1 text-[11px] font-medium rounded-full border transition-all cursor-pointer"
          :class="activeType === t.key
            ? 'bg-admin-accent text-admin-accent-fg border-admin-accent'
            : 'bg-admin-surface text-admin-muted border-admin-border hover:border-admin-accent hover:text-admin-accent'"
          @click="activeType = t.key"
        >
          {{ t.label }} <span class="opacity-60">{{ t.count }}</span>
        </button>
      </div>
      <div class="media-usage-tools flex items-center gap-3">
        <span id="media-post-label" class="text-[10px] font-medium text-admin-muted uppercase tracking-wide">{{ t('media.usage.post') }}</span>
        <div class="w-[150px]" data-testid="media-post-filter" @focusin="loadPostOptions" @pointerdown="loadPostOptions">
          <SearchSelect v-model="usagePost" :options="postSelectOptions" label-key="label" value-key="value" size="sm" full-width :clearable="false" :placeholder="t('media.usage.allPosts')" aria-labelledby="media-post-label" />
        </div>
        <button
          class="px-2.5 py-1 text-[11px] font-medium rounded-full border transition-all cursor-pointer"
          :class="notUsed ? 'bg-admin-accent text-admin-accent-fg border-admin-accent' : 'bg-admin-surface text-admin-muted border-admin-border hover:border-admin-accent hover:text-admin-accent'"
          :aria-pressed="notUsed"
          @click="notUsed = !notUsed"
        >
          {{ t('media.usage.notUsed') }} <span class="opacity-60">{{ notUsedCount }}</span>
        </button>
      </div>
      <!-- Backend filter pills -->
      <div v-if="hasMultipleBackends" class="flex items-center gap-1 pl-2.5 ml-0.5 border-l border-admin-border">
        <span class="text-[10px] font-medium text-admin-muted uppercase tracking-wide mr-0.5">Backend</span>
        <button
          class="px-2 py-1 text-[11px] font-medium rounded border transition-all cursor-pointer flex items-center gap-1"
          :class="activeBackend === 'all'
            ? 'bg-admin-accent-soft text-admin-accent-text border-admin-accent'
            : 'bg-admin-surface text-admin-muted border-admin-border hover:border-admin-accent'"
          @click="activeBackend = 'all'"
        >
          All
        </button>
        <button
          v-for="b in mediaConfig?.backends"
          :key="b.name"
          class="px-2 py-1 text-[11px] font-medium rounded border transition-all cursor-pointer flex items-center gap-1.5"
          :class="activeBackend === b.name
            ? 'bg-admin-accent-soft text-admin-accent-text border-admin-accent'
            : 'bg-admin-surface text-admin-muted border-admin-border hover:border-admin-border'"
          @click="activeBackend = b.name"
        >
          <span
            class="w-1.5 h-1.5 rounded-full"
            :class="b.type === 's3' ? 'bg-amber-400' : 'bg-green-400'"
          ></span>
          {{ b.name }}
          <span class="opacity-50">{{ backendCounts[b.name]?.count ?? 0 }}</span>
        </button>
      </div>
      <div class="flex-1"></div>
      <label
        v-if="systemCount > 0"
        class="flex items-center gap-1.5 text-[11px] text-admin-muted cursor-pointer select-none"
      >
        <input
          v-model="showSystem"
          type="checkbox"
          class="accent-admin-accent"
        >
        System <span class="text-admin-muted">({{ systemCount }})</span>
      </label>
      <button
        class="px-2.5 py-1 text-[11px] font-medium rounded border transition-all cursor-pointer flex items-center gap-1"
        :class="selectMode
          ? 'bg-admin-accent-soft text-admin-accent-text border-admin-accent'
          : 'bg-admin-surface text-admin-muted border-admin-border hover:text-admin-muted'"
        @click="toggleSelectMode"
      >
        <div class="i-carbon-checkbox-checked text-xs" v-if="selectMode"></div>
        <div class="i-carbon-checkbox text-xs" v-else></div>
        Select
      </button>
      <div class="flex items-center gap-1">
        <button
          v-for="s in (['date', 'name', 'size'] as const)"
          :key="s"
          class="px-2 py-1 text-[11px] font-medium rounded border transition-all cursor-pointer"
          :class="sortBy === s
            ? 'bg-admin-surface text-admin-fg border-admin-border'
            : 'bg-admin-surface text-admin-muted border-admin-border hover:text-admin-muted'"
          @click="toggleSort(s)"
        >
          {{ s.charAt(0).toUpperCase() + s.slice(1) }}
          <template v-if="sortBy === s">{{ sortAsc ? '↑' : '↓' }}</template>
        </button>
      </div>
    </div>

    <div class="flex-1 overflow-y-auto p-4 sm:p-8">
      <!-- Error -->
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Upload panel -->
      <div v-if="showUpload" class="mb-5 p-4 bg-admin-surface rounded-lg border border-admin-border">
        <div class="text-sm font-medium text-admin-fg mb-3">Upload files</div>
        <p v-if="refreshingDestinations" class="mb-3 text-xs text-admin-muted" role="status">
          {{ mediaText('mediaPage.refreshingUploadDestinations') }}
        </p>
        <p v-else-if="refreshFailed" class="mb-3 text-xs text-admin-warning-text" role="status">
          {{ mediaText('mediaPage.uploadDestinationsRefreshFailed') }}
        </p>
        <p v-else-if="!loading && !mediaConfig && !settingsForbidden" class="mb-3 text-xs text-admin-warning-text" role="status">
          {{ mediaText('mediaPage.uploadDestinationsLoadFailed') }}
        </p>
        <p v-else-if="!loading && !spacesLoaded" class="mb-3 text-xs text-admin-warning-text" role="status">
          {{ mediaText('mediaPage.uploadSpacesLoadFailed') }}
        </p>
        <p v-else-if="!loading && mediaConfig && !uploadBackends.length" class="mb-3 text-xs text-admin-warning-text" role="status">
          {{ mediaText('mediaPage.uploadStorageUnavailable') }}
        </p>
        <p v-else-if="!loading && !effectiveDefault && !canUpload && uploadTargetInfo()?.backend_name" class="mb-3 text-xs text-admin-warning-text" role="status">
          {{ mediaText('mediaPage.uploadSpaceStorageUnavailable', { name: uploadTargetInfo()?.backend_name }) }}
        </p>
        <p v-else-if="!loading && !effectiveDefault && !canUpload" class="mb-3 text-xs text-admin-warning-text" role="status">
          {{ mediaText('mediaPage.uploadDefaultUnavailable') }}
        </p>
        <p v-else-if="defaultChanged" class="mb-3 text-xs text-admin-warning-text" role="status">
          {{ mediaText('mediaPage.uploadDefaultChanged') }}
        </p>
        <UploadUsageLine ref="usageLine" />
        <div class="flex flex-wrap items-end gap-3">
          <div v-if="spaces.length > 0" class="flex flex-col gap-1">
            <label class="text-[11px] text-admin-muted">Space</label>
            <select
              v-model="uploadSpace"
              class="input-base text-sm py-1.5 w-40"
              :disabled="uploading"
            >
              <option value="">Shared (root)</option>
              <option v-for="s in spaces" :key="s.slug" :value="s.slug">{{ s.name }}</option>
            </select>
          </div>
          <div v-if="showBackendPicker" class="flex flex-col gap-1 min-w-0">
            <label :for="uploadBackendId" class="text-[11px] text-admin-muted">{{ mediaText('mediaPage.uploadBackend') }}</label>
            <select
              :id="uploadBackendId"
              v-model="uploadBackend"
              class="input-base text-sm py-1.5 min-w-36 max-w-full"
              :disabled="uploading"
            >
              <option v-if="!effectiveDefault || !uploadBackend" value="" disabled>{{ mediaText('mediaPage.selectBackend') }}</option>
              <option v-if="effectiveDefault" :value="effectiveDefault">
                {{ mediaText('mediaPage.uploadDefault', { value: storageLabel(effectiveDefault) }) }}
              </option>
              <option
                v-for="b in uploadBackends.filter(b => b.name !== effectiveDefault)"
                :key="b.name"
                :value="b.name"
              >
                {{ storageLabel(b.name) }}
              </option>
            </select>
          </div>
          <button
            class="btn-primary"
            :disabled="uploading || !canUpload"
            @click="triggerFileInput"
          >
            {{ mediaText('mediaPage.chooseFiles') }}
          </button>
          <button
            class="px-3 py-1.5 text-sm rounded-md border border-admin-border text-admin-muted hover:bg-admin-surface transition-colors"
            :disabled="uploading"
            @click="showUpload = false"
          >
            Cancel
          </button>
        </div>
        <p v-if="privateToS3" class="mt-3 mb-0 text-xs text-admin-warning-text" role="status">
          {{ mediaText('mediaPage.uploadPrivateToS3') }}
        </p>
        <input
          ref="fileInputRef"
          type="file"
          multiple
          class="hidden"
          :disabled="uploading || !canUpload"
          @change="handleFileSelect"
        >
      </div>


      <!-- Loading -->
      <LoadingPlaceholder v-if="loading" text="Loading media..." />

      <!-- Empty -->
      <EmptyState v-else-if="files.length === 0 && !error" icon="i-carbon-image">No media files yet.</EmptyState>
      <EmptyState v-else-if="filteredFiles.length === 0 && !error" compact>No files match your filters.</EmptyState>

      <!-- Grid + Detail -->
      <div v-else class="flex flex-col gap-6 md:flex-row">
        <!-- Media grid -->
        <div class="flex-1 min-w-0">
          <div class="grid gap-3" style="grid-template-columns: repeat(auto-fill, minmax(150px, 1fr))">
            <div
              v-for="file in filteredFiles"
              :key="file.filename"
              class="media-card group rounded-lg border overflow-hidden cursor-pointer transition-all"
              :class="[
                selected?.filename === file.filename
                  ? 'ring-2 ring-admin-accent border-admin-accent shadow-md bg-admin-accent-soft'
                  : bulkSelected.has(file.filename)
                    ? 'ring-2 ring-admin-accent border-admin-accent bg-admin-accent-soft'
                    : 'bg-admin-surface border-admin-border hover:border-admin-border hover:shadow-sm',
              ]"
              @click="selectFile(file, $event)"
            >
              <MediaCard
                :file="file"
                :select-mode="selectMode"
                :bulk-selected="bulkSelected"
                :has-multiple-backends="hasMultipleBackends"
                :active-space="activeSpace"
                @toggle-bulk-select="toggleBulkSelect"
                @open-usage="openUsage(file)"
              />
            </div>
          </div>
          <div class="mt-2 text-[10px] text-admin-muted">
            <template v-if="selectMode">
              <kbd class="px-1 py-0.5 rounded border border-admin-border bg-admin-surface text-admin-muted text-[10px]">Esc</kbd> exits select mode,
              <kbd class="px-1 py-0.5 rounded border border-admin-border bg-admin-surface text-admin-muted text-[10px]">Shift</kbd>+Click selects a range
            </template>
            <template v-else>
              <kbd class="px-1 py-0.5 rounded border border-admin-border bg-admin-surface text-admin-muted text-[10px]">Ctrl</kbd>+Click to multi-select
            </template>
          </div>
        </div>

        <MediaDetailPanel
          v-model:bulk-move-target="bulkMoveTarget"
          v-model:show-bulk-move-modal="showBulkMoveModal"
          v-model:confirm-bulk-delete="confirmBulkDelete"
          v-model:show-usage-modal="showUsageModal"
          v-model:single-move-target="singleMoveTarget"
          v-model:show-single-move-modal="showSingleMoveModal"
          v-model:confirm-delete="confirmDelete"
          :files="files"
          :bulk-mode="bulkMode"
          :bulk-selected="bulkSelected"
          :bulk-downloading="bulkDownloading"
          :spaces="spaces"
          :selected="selected"
          :has-multiple-backends="hasMultipleBackends"
          :usage="usage"
          :usage-loading="usageLoading"
          @encode="openEncode"
          @download="executeBulkDownload"
          @deselect-all="deselectAll"
          @open-preview="openPreview"
          @toggle-visibility="onToggleVisibility"
        />
      </div>
    </div>

    <MediaBulkBar
      v-model:confirm-bulk-delete="confirmBulkDelete"
      :bulk-mode="bulkMode"
      :bulk-selected="bulkSelected"
      :bulk-downloading="bulkDownloading"
      @select-all-visible="selectAllVisible"
      @deselect-all="deselectAll"
      @encode="openEncode"
      @download="executeBulkDownload"
    />

    <EncodeMediaModal
      v-if="showEncodeModal"
      :filenames="encodeFilenames"
      @queued="handleQueued"
      @close="closeEncode"
    />

    <MediaPreviewModal v-if="showPreview && selected" :selected="selected" @close="showPreview = false" />

    <MediaPageDialogs
      v-model:show-usage-modal="showUsageModal"
      v-model:confirm-delete="confirmDelete"
      v-model:confirm-bulk-delete="confirmBulkDelete"
      v-model:show-bulk-move-modal="showBulkMoveModal"
      v-model:bulk-move-target="bulkMoveTarget"
      v-model:show-single-move-modal="showSingleMoveModal"
      v-model:single-move-target="singleMoveTarget"
      :selected="selected"
      :usage="usage"
      :deleting="deleting"
      :bulk-selected="bulkSelected"
      :bulk-deleting="bulkDeleting"
      :bulk-moving="bulkMoving"
      :move-error="moveError"
      :spaces="spaces"
      @delete="executeDelete"
      @bulk-delete="executeBulkDelete"
      @bulk-move="executeBulkMove"
      @single-move="executeSingleMove"
    />
  </div>
</template>

<style scoped>
.fade-enter-active,
.fade-leave-active {
  transition: opacity 0.15s ease;
}
.fade-enter-from,
.fade-leave-to {
  opacity: 0;
}
@media (max-width: 699px) {
  .media-usage-tools > button, .media-usage-tools :deep(.select-trigger) { min-height: 44px; }
}
</style>
