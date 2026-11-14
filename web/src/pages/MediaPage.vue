<script setup lang="ts">
import { ref, computed, watch, onMounted, onUnmounted } from 'vue'
import { useRouter } from 'vue-router'
import { listAdminMedia, getMediaUsage, uploadMedia, deleteMedia, bulkDeleteMedia, downloadMediaZip, bulkMoveMedia, getMediaConfig, setMediaVisibility } from '@/api/media'
import { listSpaces } from '@/api/client'
import type { AdminMediaEntry, MediaUsage, SpaceInfo, MediaConfigResponse } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import BaseModal from '@/components/ui/BaseModal.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import EncodeMediaModal from '@/components/encoding/EncodeMediaModal.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import { classifyMedia, mediaIcon, fileExtension, isPreviewable, type MediaCategory } from '@/utils/mediaTypes'
import { toErrorMessage } from '@/utils/error'
import { useI18n } from 'vue-i18n'

const router = useRouter()
const { t } = useI18n()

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
const activeSpace = ref<string>('all') // 'all', 'shared', or a space slug
const uploadSpace = ref<string>('') // space to upload into (empty = shared/root)
const uploadBackend = ref<string>('') // backend to upload into (empty = default)
const mediaConfig = ref<MediaConfigResponse | null>(null)
const hasMultipleBackends = computed(() => (mediaConfig.value?.backends.length ?? 0) > 1)
const activeBackend = ref<string>('all')
const spaceSearchQuery = ref('')
const spaceDropdownOpen = ref(false)

// Upload state
const showUpload = ref(false)
const uploading = ref(false)
const fileInputRef = ref<HTMLInputElement | null>(null)

// Drag-and-drop
const dragging = ref(false)
let dragCounter = 0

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

// Preview modal
const showPreview = ref(false)
const previewZoom = ref(1)
const previewPanX = ref(0)
const previewPanY = ref(0)
const isPanning = ref(false)
const panStart = ref({ x: 0, y: 0 })
const panOrigin = ref({ x: 0, y: 0 })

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

const bulkMode = computed(() => bulkSelected.value.size > 0)

const bulkTotalSize = computed(() => {
  let total = 0
  for (const f of files.value) {
    if (bulkSelected.value.has(f.filename)) total += f.size
  }
  return total
})


// Snippet copied feedback
const snippetCopied = ref(false)
async function copySnippet(filename: string) {
  try {
    await navigator.clipboard.writeText(`#media("${filename}")`)
    snippetCopied.value = true
    setTimeout(() => { snippetCopied.value = false }, 1500)
  } catch { /* clipboard API not available */ }
}

// Single-file move
const showSingleMoveModal = ref(false)
const singleMoveTarget = ref('')
async function executeSingleMove() {
  if (!selected.value) return
  bulkMoving.value = true
  error.value = ''
  try {
    await bulkMoveMedia([selected.value.filename], singleMoveTarget.value)
    files.value = await listAdminMedia()
    selected.value = null
    showSingleMoveModal.value = false
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not move the files. Try again.')
  } finally {
    bulkMoving.value = false
  }
}

const { loading } = usePageLoad(async () => {
  const [mediaList, spaceList, mc] = await Promise.all([
    listAdminMedia(), listSpaces(), getMediaConfig(),
  ])
  files.value = mediaList
  spaces.value = spaceList
  mediaConfig.value = mc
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

const filteredFiles = computed(() => {
  let result = files.value

  // Exclude system files unless toggle is on
  if (!showSystem.value) {
    result = result.filter(f => !isSystemFile(f.filename))
  }

  // Space filter
  if (activeSpace.value !== 'all') {
    result = result.filter(f => fileSpace(f.filename) === activeSpace.value)
  }

  // Type filter
  if (activeType.value !== 'all') {
    result = result.filter(f => classifyMedia(f.filename) === activeType.value)
  }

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

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

function formatDate(ts: number): string {
  return new Date(ts * 1000).toLocaleDateString('en-US', {
    month: 'short', day: 'numeric', year: 'numeric',
  })
}

function isImage(name: string): boolean {
  return classifyMedia(name) === 'image'
}

function isVideo(name: string): boolean {
  return classifyMedia(name) === 'video'
}

function isAudio(name: string): boolean {
  return classifyMedia(name) === 'audio'
}

function isSystemFile(name: string): boolean {
  return name.startsWith('_meta/')
}

// Preview zoom/pan
function openPreview() {
  previewZoom.value = 1
  previewPanX.value = 0
  previewPanY.value = 0
  showPreview.value = true
}

function onPreviewWheel(e: WheelEvent) {
  e.preventDefault()
  const delta = e.deltaY > 0 ? -0.15 : 0.15
  previewZoom.value = Math.min(8, Math.max(0.25, previewZoom.value + delta * previewZoom.value))
}

function onPreviewPointerDown(e: PointerEvent) {
  if (previewZoom.value <= 1) return
  isPanning.value = true
  panStart.value = { x: e.clientX, y: e.clientY }
  panOrigin.value = { x: previewPanX.value, y: previewPanY.value }
  ;(e.target as HTMLElement).setPointerCapture(e.pointerId)
}

function onPreviewPointerMove(e: PointerEvent) {
  if (!isPanning.value) return
  previewPanX.value = panOrigin.value.x + (e.clientX - panStart.value.x)
  previewPanY.value = panOrigin.value.y + (e.clientY - panStart.value.y)
}

function onPreviewPointerUp() {
  isPanning.value = false
}

function resetPreviewZoom() {
  previewZoom.value = 1
  previewPanX.value = 0
  previewPanY.value = 0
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

function toggleSort(field: 'date' | 'name' | 'size') {
  if (sortBy.value === field) {
    sortAsc.value = !sortAsc.value
  } else {
    sortBy.value = field
    sortAsc.value = field === 'name'
  }
}

// Drag-and-drop
function onDragEnter(e: DragEvent) {
  e.preventDefault()
  dragCounter++
  if (e.dataTransfer?.types.includes('Files')) dragging.value = true
}

function onDragLeave(e: DragEvent) {
  e.preventDefault()
  dragCounter--
  if (dragCounter <= 0) { dragCounter = 0; dragging.value = false }
}

function onDragOver(e: DragEvent) {
  e.preventDefault()
}

/** Determine the target space for uploads: explicit selector > active filter > none */
function uploadTargetSpace(): string | undefined {
  if (uploadSpace.value) return uploadSpace.value
  if (activeSpace.value !== 'all' && activeSpace.value !== 'shared') return activeSpace.value
  return undefined
}

async function onDrop(e: DragEvent) {
  e.preventDefault()
  dragCounter = 0
  dragging.value = false

  const dt = e.dataTransfer
  if (!dt?.files.length) return

  uploading.value = true
  error.value = ''
  try {
    await uploadMedia(dt.files, uploadTargetSpace(), uploadBackend.value || undefined)
    files.value = await listAdminMedia()
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not upload the files. Try again.')
  } finally {
    uploading.value = false
  }
}

function triggerFileInput() {
  fileInputRef.value?.click()
}

async function handleFileSelect(e: Event) {
  const input = e.target as HTMLInputElement
  if (!input.files?.length) return

  uploading.value = true
  error.value = ''
  try {
    await uploadMedia(input.files, uploadTargetSpace(), uploadBackend.value || undefined)
    files.value = await listAdminMedia()
    showUpload.value = false
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not upload the files. Try again.')
  } finally {
    uploading.value = false
    input.value = ''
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
  } finally {
    bulkDeleting.value = false
  }
}

async function executeBulkMove() {
  bulkMoving.value = true
  error.value = ''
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
    error.value = toErrorMessage(e, 'Could not move the files. Try again.')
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

// Escape key to clear all selections
function onKeyDown(e: KeyboardEvent) {
  if (e.key === 'Escape') {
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
    @dragover="onDragOver"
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
                  class="w-full flex items-center justify-between px-3 py-2 text-sm cursor-pointer transition-colors border-0 bg-transparent text-left"
                  :class="activeSpace === tab.key
                    ? 'bg-admin-accent-soft text-admin-accent font-medium'
                    : 'text-admin-fg hover:bg-admin-surface'"
                  @click="selectSpace(tab.key)"
                >
                  <span class="truncate">{{ tab.label }}</span>
                  <span class="text-[10px] text-admin-muted ml-2 shrink-0">{{ t('media.fileCount', { n: tab.count }) }}, {{ formatSize(tab.size) }}</span>
                </button>
                <div v-if="filteredSpaceTabs.length === 0" class="px-3 py-3 text-sm text-admin-muted text-center">
                  No matching spaces
                </div>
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
      <!-- Backend filter pills -->
      <div v-if="hasMultipleBackends" class="flex items-center gap-1 pl-2.5 ml-0.5 border-l border-admin-border">
        <span class="text-[10px] font-medium text-admin-muted uppercase tracking-wide mr-0.5">Backend</span>
        <button
          class="px-2 py-1 text-[11px] font-medium rounded border transition-all cursor-pointer flex items-center gap-1"
          :class="activeBackend === 'all'
            ? 'bg-admin-accent-soft text-admin-accent border-admin-accent'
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
            ? (b.type === 's3'
              ? 'bg-amber-50 text-amber-700 border-amber-200'
              : 'bg-green-50 text-green-700 border-green-200')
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
          ? 'bg-admin-accent-soft text-admin-accent border-admin-accent'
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
        <div class="flex flex-wrap items-end gap-3">
          <div v-if="spaces.length > 0" class="flex flex-col gap-1">
            <label class="text-[11px] text-admin-muted">Space</label>
            <select
              v-model="uploadSpace"
              class="input-base text-sm py-1.5 w-40"
            >
              <option value="">Shared (root)</option>
              <option v-for="s in spaces" :key="s.slug" :value="s.slug">{{ s.name }}</option>
            </select>
          </div>
          <div v-if="hasMultipleBackends" class="flex flex-col gap-1">
            <label class="text-[11px] text-admin-muted">Backend</label>
            <select
              v-model="uploadBackend"
              class="input-base text-sm py-1.5 w-36"
            >
              <option value="">{{ mediaConfig?.default_backend }} (default)</option>
              <option
                v-for="b in mediaConfig?.backends.filter(b => b.name !== mediaConfig?.default_backend)"
                :key="b.name"
                :value="b.name"
              >
                {{ b.name }}
              </option>
            </select>
          </div>
          <button
            class="btn-primary"
            :disabled="uploading"
            @click="triggerFileInput"
          >
            {{ uploading ? 'Uploading...' : 'Choose files' }}
          </button>
          <button
            class="px-3 py-1.5 text-sm rounded-md border border-admin-border text-admin-muted hover:bg-admin-surface transition-colors"
            @click="showUpload = false"
          >
            Cancel
          </button>
        </div>
        <input
          ref="fileInputRef"
          type="file"
          multiple
          class="hidden"
          @change="handleFileSelect"
        >
      </div>


      <!-- Loading -->
      <LoadingPlaceholder v-if="loading" text="Loading media..." />

      <!-- Empty -->
      <EmptyState v-else-if="filteredFiles.length === 0 && !error">
        <template v-if="files.length === 0">No media files yet.</template>
        <template v-else>No files match your filters.</template>
      </EmptyState>

      <!-- Grid + Detail -->
      <div v-else class="flex flex-col gap-6 md:flex-row">
        <!-- Media grid -->
        <div class="flex-1 min-w-0">
          <div class="grid gap-3" style="grid-template-columns: repeat(auto-fill, minmax(150px, 1fr))">
            <div
              v-for="file in filteredFiles"
              :key="file.filename"
              class="media-card group bg-admin-surface rounded-lg border overflow-hidden cursor-pointer transition-all"
              :class="[
                selected?.filename === file.filename
                  ? 'ring-2 ring-admin-accent border-admin-accent shadow-md bg-admin-accent-soft'
                  : bulkSelected.has(file.filename)
                    ? 'ring-2 ring-admin-accent border-admin-accent bg-admin-accent-soft'
                    : 'border-admin-border hover:border-admin-border hover:shadow-sm',
              ]"
              @click="selectFile(file, $event)"
            >
              <!-- Thumbnail area -->
              <div class="aspect-square bg-admin-surface flex items-center justify-center overflow-hidden relative">
                <template v-if="isImage(file.filename)">
                  <img :src="file.url" :alt="file.filename" class="w-full h-full object-cover" loading="lazy" draggable="false">
                </template>
                <template v-else>
                  <div class="flex flex-col items-center gap-1.5">
                    <div :class="mediaIcon(classifyMedia(file.filename))" class="text-3xl text-admin-muted"></div>
                  </div>
                  <span class="absolute bottom-1.5 right-1.5 text-[10px] font-semibold uppercase px-1.5 py-0.5 rounded bg-black/50 text-white tracking-wide">
                    .{{ fileExtension(file.filename) }}
                  </span>
                </template>
                <span
                  v-if="isSystemFile(file.filename)"
                  class="absolute top-1.5 left-1.5 text-[9px] font-semibold uppercase px-1.5 py-0.5 rounded bg-amber-100 text-amber-700"
                >
                  System
                </span>
                <!-- Private lock badge -->
                <div
                  v-if="file.is_private"
                  class="absolute bottom-1.5 left-1.5 w-5 h-5 flex items-center justify-center rounded bg-black/50 text-white"
                  :title="t('media.private.lockTitle')"
                  :aria-label="t('media.private.lockTitle')"
                  data-testid="media-private-lock"
                >
                  <div class="i-carbon-locked text-xs"></div>
                </div>
                <!-- Backend badge -->
                <span
                  v-if="hasMultipleBackends && !selectMode"
                  class="absolute top-1.5 right-1.5 text-[9px] font-semibold px-1.5 py-0.5 rounded"
                  :class="file.backend === 'local'
                    ? 'bg-green-500/15 text-green-700'
                    : 'bg-amber-500/15 text-amber-700'"
                >
                  {{ file.backend }}
                </span>
                <!-- Select mode checkbox -->
                <div
                  v-if="selectMode"
                  class="absolute top-1.5 right-1.5 z-10 w-5 h-5 rounded flex items-center justify-center cursor-pointer shadow"
                  :class="bulkSelected.has(file.filename)
                    ? 'bg-admin-accent text-admin-accent-fg'
                    : 'bg-admin-surface/90 border border-admin-border'"
                  @click.stop="toggleBulkSelect(file.filename, $event)"
                >
                  <span v-if="bulkSelected.has(file.filename)" class="text-[11px] font-bold leading-none">&#10003;</span>
                </div>
              </div>
              <!-- Info -->
              <div class="p-2.5">
                <div class="text-xs font-medium text-admin-fg truncate">{{ file.filename.includes('/') ? file.filename.split('/').pop() : file.filename }}</div>
                <div class="flex items-center gap-1.5 text-[10px] text-admin-muted">
                  <span>{{ formatSize(file.size) }}</span>
                  <span
                    v-if="activeSpace === 'all' && file.filename.includes('/') && !isSystemFile(file.filename)"
                    class="px-1 py-0.5 rounded bg-admin-surface text-admin-muted text-[9px] font-medium"
                  >{{ file.filename.split('/')[0] }}</span>
                </div>
              </div>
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

        <!-- Bulk summary panel -->
        <div
          v-if="bulkMode"
          class="w-full shrink-0 bg-admin-surface rounded-lg border border-admin-border p-4 self-start md:sticky md:top-0 md:w-[260px]"
        >
          <div class="text-center">
            <div class="text-4xl font-bold text-admin-accent leading-tight">{{ bulkSelected.size }}</div>
            <div class="text-sm text-admin-muted mb-3">files selected</div>
            <div class="text-[11px] text-admin-muted mb-5">Total size: {{ formatSize(bulkTotalSize) }}</div>
            <div class="flex flex-col gap-2">
              <button
                data-testid="encode-selected-media"
                class="w-full px-3 py-2 text-sm font-semibold rounded-md bg-admin-accent hover:opacity-90 text-admin-accent-fg border-0 cursor-pointer transition-opacity flex items-center justify-center gap-1.5"
                @click="openEncode"
              >
                <div class="i-carbon-media-library text-base"></div>
                Encode
              </button>
              <button
                class="w-full px-3 py-2 text-sm font-semibold rounded-md bg-admin-accent hover:opacity-90 text-admin-accent-fg border-0 cursor-pointer transition-opacity flex items-center justify-center gap-1.5"
                :disabled="bulkDownloading"
                @click="executeBulkDownload"
              >
                <div class="i-carbon-download text-base"></div>
                {{ bulkDownloading ? 'Downloading...' : 'Download as ZIP' }}
              </button>
              <button
                v-if="spaces.length > 0"
                class="w-full px-3 py-2 text-sm font-semibold rounded-md border border-admin-border text-admin-fg hover:bg-admin-surface cursor-pointer transition-colors flex items-center justify-center gap-1.5"
                @click="bulkMoveTarget = ''; showBulkMoveModal = true"
              >
                <div class="i-carbon-folder-move-to text-base"></div>
                Move to...
              </button>
              <button
                class="w-full px-3 py-2 text-sm font-semibold rounded-md border border-red-200 text-red-500 hover:bg-red-50 cursor-pointer transition-colors flex items-center justify-center gap-1.5"
                @click="confirmBulkDelete = true"
              >
                <div class="i-carbon-trash-can text-base"></div>
                {{ t('media.deleteFiles', { n: bulkSelected.size }) }}
              </button>
              <button
                class="w-full px-3 py-1.5 text-sm rounded-md border border-admin-border text-admin-muted hover:bg-admin-surface cursor-pointer transition-colors"
                @click="deselectAll"
              >
                Deselect all
              </button>
            </div>
          </div>
        </div>

        <!-- Detail panel (always visible) -->
        <div
          v-if="!bulkMode"
          data-testid="media-detail-panel"
          class="w-full shrink-0 self-start md:sticky md:top-0 md:w-[260px]"
        >
          <!-- File selected -->
          <div v-if="selected" class="bg-admin-surface rounded-lg border border-admin-border overflow-hidden">
            <!-- Preview -->
            <div
              class="aspect-square bg-admin-surface flex items-center justify-center overflow-hidden relative group"
              :class="isPreviewable(selected.filename) ? 'cursor-pointer' : ''"
              @click="isPreviewable(selected.filename) && openPreview()"
            >
              <template v-if="isImage(selected.filename)">
                <img :src="selected.url" :alt="selected.filename" class="w-full h-full object-cover">
              </template>
              <template v-else-if="isVideo(selected.filename)">
                <video :src="selected.url" class="w-full h-full object-contain bg-black" muted></video>
              </template>
              <template v-else>
                <div :class="mediaIcon(classifyMedia(selected.filename))" class="text-5xl text-admin-muted"></div>
              </template>
              <div
                v-if="isPreviewable(selected.filename)"
                class="absolute bottom-2 right-2 w-7 h-7 rounded bg-black/50 text-white flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity"
              >
                <div class="i-carbon-maximize text-sm"></div>
              </div>
            </div>

            <div class="p-3.5">
              <!-- Filename -->
              <div class="text-[13px] font-semibold text-admin-fg break-all">{{ selected.filename }}</div>

              <!-- Metadata -->
              <div class="mt-2">
                <div class="flex justify-between text-[11px] py-1 border-b border-admin-border">
                  <span class="text-admin-muted">Type</span>
                  <span class="text-admin-fg font-medium">{{ selected.content_type }}</span>
                </div>
                <div class="flex justify-between text-[11px] py-1 border-b border-admin-border">
                  <span class="text-admin-muted">Size</span>
                  <span class="text-admin-fg font-medium">{{ formatSize(selected.size) }}</span>
                </div>
                <div class="flex justify-between text-[11px] py-1 border-b border-admin-border">
                  <span class="text-admin-muted">Uploaded</span>
                  <span class="text-admin-fg font-medium">{{ formatDate(selected.uploaded_at) }}</span>
                </div>
                <div class="flex justify-between text-[11px] py-1 border-b border-admin-border">
                  <span class="text-admin-muted">By</span>
                  <span class="text-admin-fg font-medium">{{ selected.uploaded_by_name || '—' }}</span>
                </div>
                <div v-if="hasMultipleBackends" class="flex justify-between text-[11px] py-1 border-b border-admin-border">
                  <span class="text-admin-muted">Backend</span>
                  <span class="text-admin-fg font-medium">{{ selected.backend }}</span>
                </div>
                <div class="flex justify-between items-center text-[11px] py-1 border-b border-admin-border">
                  <span class="text-admin-muted">Visibility</span>
                  <button
                    class="flex items-center gap-1 px-1.5 py-0.5 rounded text-[10px] font-medium transition-colors cursor-pointer border-0 bg-transparent"
                    :class="selected.is_private
                      ? 'text-amber-700 bg-amber-50 hover:bg-amber-100'
                      : 'text-admin-muted bg-admin-surface hover:bg-admin-accent-soft'"
                    :title="selected.is_private ? t('media.private.makePublic') : t('media.private.makePrivate')"
                    :data-testid="`media-toggle-private-${selected.filename}`"
                    @click.stop="onToggleVisibility(selected)"
                  >
                    <div :class="selected.is_private ? 'i-carbon-locked' : 'i-carbon-unlocked'" class="text-xs"></div>
                    {{ selected.is_private ? t('media.private.makePublic') : t('media.private.makePrivate') }}
                  </button>
                </div>
              </div>

              <!-- S3 private limitation warning -->
              <div
                v-if="selected.is_private && selected.backend_kind === 's3'"
                class="mt-2 text-[10px] text-amber-700 bg-amber-50 px-2.5 py-1.5 rounded"
                :data-testid="`media-s3-private-warning-${selected.filename}`"
              >
                {{ t('media.private.s3LimitationWarning') }}
              </div>

              <!-- Typst snippet -->
              <div class="flex items-center gap-1.5 mt-2.5">
                <div class="flex-1 text-[11px] font-mono bg-admin-surface px-2 py-1.5 rounded text-admin-muted truncate">
                  #media("{{ selected.filename }}")
                </div>
                <button
                  class="w-7 h-7 flex items-center justify-center rounded text-admin-muted hover:text-admin-accent hover:bg-admin-accent-soft transition-colors cursor-pointer shrink-0 border-0 bg-transparent"
                  :title="snippetCopied ? 'Copied!' : 'Copy Typst snippet'"
                  @click="copySnippet(selected.filename)"
                >
                  <div :class="snippetCopied ? 'i-carbon-checkmark' : 'i-carbon-copy'" class="text-sm"></div>
                </button>
              </div>

              <!-- Usage -->
              <div class="mt-3">
                <div v-if="usageLoading" class="text-[11px] text-admin-muted italic">Scanning usage...</div>
                <template v-else>
                  <div class="text-[11px] font-semibold text-admin-fg mb-1">
                    {{ usage.length === 0 ? 'Not used in any posts' : `Used in ${usage.length} post${usage.length === 1 ? '' : 's'}` }}
                  </div>
                  <ul v-if="usage.length > 0" class="list-none p-0 m-0">
                    <li
                      v-for="u in usage.slice(0, 2)"
                      :key="`${u.space}/${u.category}/${u.slug}`"
                      class="text-[11px] py-0.5 truncate"
                    >
                      <span class="text-admin-muted mr-1.5">&bull;</span>
                      <a
                        class="text-admin-accent hover:underline cursor-pointer"
                        @click="router.push(`/editor/${u.space}/${u.category}/${u.slug}`)"
                      >{{ u.title }}</a>
                    </li>
                  </ul>
                  <button
                    v-if="usage.length > 2"
                    class="text-[10px] text-admin-accent hover:underline mt-0.5 pl-3 cursor-pointer bg-transparent border-0 p-0"
                    @click="showUsageModal = true"
                  >
                    and {{ usage.length - 2 }} more...
                  </button>
                </template>
              </div>

              <!-- Usage warning -->
              <div
                v-if="usage.length > 0"
                class="mt-3 text-[10px] text-red-600 bg-red-50 px-2.5 py-1.5 rounded"
              >
                Referenced in {{ usage.length }} post{{ usage.length === 1 ? '' : 's' }} — deletion will break {{ usage.length === 1 ? 'that reference' : 'those references' }}.
              </div>
            </div>

            <!-- Actions -->
            <div class="grid grid-cols-2 gap-2 px-3.5 pb-3.5">
              <button
                class="px-3 py-1.5 text-xs font-medium rounded-md border border-admin-border text-admin-muted hover:bg-admin-surface transition-colors cursor-pointer"
                @click="router.push({ path: '/admin/baitai', query: { media: selected.filename } })"
              >
                Recent encodes
              </button>
              <button
                data-testid="encode-single-media"
                class="px-3 py-1.5 text-xs font-medium rounded-md bg-admin-accent text-admin-accent-fg hover:opacity-90 transition-opacity cursor-pointer border-0"
                @click="openEncode"
              >
                Encode
              </button>
              <button
                v-if="spaces.length > 0"
                class="px-3 py-1.5 text-xs font-medium rounded-md border border-admin-border text-admin-muted hover:bg-admin-surface transition-colors cursor-pointer"
                @click="singleMoveTarget = ''; showSingleMoveModal = true"
              >
                Move
              </button>
              <button
                class="px-3 py-1.5 text-xs font-medium rounded-md border border-admin-border text-red-500 hover:bg-red-50 hover:border-red-200 transition-colors cursor-pointer"
                @click="confirmDelete = true"
              >
                Delete
              </button>
            </div>
          </div>

          <!-- No file selected -->
          <div v-else data-testid="media-empty-detail" class="hidden bg-admin-surface rounded-lg border border-admin-border p-8 text-center md:block">
            <div class="i-carbon-image block text-3xl text-admin-muted mx-auto mb-2"></div>
            <div class="text-xs text-admin-muted">No file selected</div>
          </div>
        </div>
      </div>
    </div>

    <!-- Bulk action bar -->
    <Transition name="slide-up">
      <div
        v-if="bulkMode"
        class="fixed bottom-6 left-1/2 -translate-x-1/2 z-50 bg-admin-rail-bg text-white rounded-lg shadow-xl px-5 py-3 flex items-center gap-4 [--admin-focus-ring:var(--admin-rail-fg)]"
      >
        <span class="text-sm font-medium">
          {{ bulkSelected.size }} file{{ bulkSelected.size === 1 ? '' : 's' }} selected
        </span>
        <button
          class="text-xs text-admin-muted hover:text-white cursor-pointer bg-transparent border-0 underline"
          @click="selectAllVisible"
        >
          Select all visible
        </button>
        <button
          class="text-xs text-admin-muted hover:text-white cursor-pointer bg-transparent border-0 underline"
          @click="deselectAll"
        >
          Deselect all
        </button>
        <div class="w-px h-5 bg-white/20"></div>
        <button
          data-testid="encode-selected-media"
          class="px-3 py-1.5 text-sm font-medium rounded-md bg-admin-accent hover:opacity-90 text-admin-accent-fg border-0 cursor-pointer transition-opacity"
          @click="openEncode"
        >
          Encode
        </button>
        <button
          class="px-3 py-1.5 text-sm font-medium rounded-md bg-admin-accent hover:opacity-90 text-admin-accent-fg border-0 cursor-pointer transition-opacity"
          :disabled="bulkDownloading"
          @click="executeBulkDownload"
        >
          {{ bulkDownloading ? 'Downloading...' : 'Download ZIP' }}
        </button>
        <button
          class="px-3 py-1.5 text-sm font-medium rounded-md bg-red-600 hover:bg-red-700 text-white border-0 cursor-pointer transition-colors"
          @click="confirmBulkDelete = true"
        >
          Delete {{ bulkSelected.size }}
        </button>
      </div>
    </Transition>

    <EncodeMediaModal
      v-if="showEncodeModal"
      :filenames="encodeFilenames"
      @queued="encodeQueued = true"
      @close="closeEncode"
    />

    <!-- Preview modal -->
    <Teleport to="body">
      <Transition name="fade">
        <div
          v-if="showPreview && selected"
          class="fixed inset-0 z-[9999] flex flex-col bg-black/85 backdrop-blur-sm"
        >
          <!-- Top bar -->
          <div class="flex items-center justify-between px-4 py-2.5 shrink-0">
            <div class="text-white/80 text-sm font-medium truncate mr-4">
              {{ selected.filename }}, {{ formatSize(selected.size) }}
            </div>
            <button
              class="w-8 h-8 rounded-full bg-admin-surface/10 text-white border-none text-lg cursor-pointer flex items-center justify-center hover:bg-admin-surface/20 shrink-0"
              @click="showPreview = false"
            >
              &times;
            </button>
          </div>

          <!-- Viewport -->
          <div
            class="flex-1 overflow-hidden relative"
            :class="previewZoom > 1 ? 'cursor-grab' : ''"
            :style="isPanning ? 'cursor: grabbing' : ''"
            @wheel.prevent="isImage(selected.filename) ? onPreviewWheel($event) : undefined"
            @pointerdown="isImage(selected.filename) ? onPreviewPointerDown($event) : undefined"
            @pointermove="onPreviewPointerMove"
            @pointerup="onPreviewPointerUp"
            @click.self="showPreview = false"
          >
            <!-- Image viewer with zoom/pan -->
            <div
              v-if="isImage(selected.filename)"
              class="w-full h-full flex items-center justify-center"
            >
              <img
                :src="selected.url"
                :alt="selected.filename"
                class="max-w-full max-h-full object-contain select-none"
                :style="{
                  transform: `scale(${previewZoom}) translate(${previewPanX / previewZoom}px, ${previewPanY / previewZoom}px)`,
                  transformOrigin: 'center center',
                  transition: isPanning ? 'none' : 'transform 0.15s ease',
                }"
                draggable="false"
              >
            </div>

            <!-- Video/audio (no zoom) -->
            <div v-else-if="isVideo(selected.filename)" class="w-full h-full flex items-center justify-center">
              <video
                :src="selected.url"
                controls
                autoplay
                class="max-w-[90vw] max-h-full bg-black rounded-lg"
              ></video>
            </div>
            <div v-else-if="isAudio(selected.filename)" class="w-full h-full flex items-center justify-center">
              <audio :src="selected.url" controls autoplay class="w-[400px] max-w-[90vw]"></audio>
            </div>
          </div>

          <!-- Bottom controls (image only) -->
          <div
            v-if="isImage(selected.filename)"
            class="flex items-center justify-center gap-3 px-4 py-2.5 shrink-0"
          >
            <button
              class="w-7 h-7 rounded bg-admin-surface/10 text-white border-none text-sm cursor-pointer flex items-center justify-center hover:bg-admin-surface/20"
              title="Zoom out"
              @click="previewZoom = Math.max(0.25, previewZoom - 0.25)"
            >
              &minus;
            </button>
            <input
              type="range"
              min="0.25"
              max="8"
              step="0.05"
              :value="previewZoom"
              class="preview-zoom-slider w-36"
              @input="previewZoom = parseFloat(($event.target as HTMLInputElement).value)"
            >
            <button
              class="w-7 h-7 rounded bg-admin-surface/10 text-white border-none text-sm cursor-pointer flex items-center justify-center hover:bg-admin-surface/20"
              title="Zoom in"
              @click="previewZoom = Math.min(8, previewZoom + 0.25)"
            >
              +
            </button>
            <span class="text-white/60 text-xs w-12 text-center tabular-nums">{{ Math.round(previewZoom * 100) }}%</span>
            <button
              class="px-2 py-1 rounded bg-admin-surface/10 text-white/70 border-none text-[11px] cursor-pointer hover:bg-admin-surface/20 hover:text-white"
              title="Reset zoom"
              @click="resetPreviewZoom"
            >
              Fit
            </button>
          </div>
        </div>
      </Transition>
    </Teleport>

    <!-- Usage modal -->
    <BaseModal
      v-if="showUsageModal && selected"
      :title="t('media.usedInPosts', { file: selected.filename, n: usage.length })"
      width="480px"
      @close="showUsageModal = false"
    >
      <div class="px-5 py-3 overflow-y-auto max-h-[60vh]">
        <a
          v-for="u in usage"
          :key="`${u.space}/${u.category}/${u.slug}`"
          class="flex items-center gap-3 py-2.5 border-b border-admin-border last:border-b-0 cursor-pointer hover:bg-admin-surface -mx-1 px-1 rounded transition-colors"
          @click="router.push(`/editor/${u.space}/${u.category}/${u.slug}`); showUsageModal = false"
        >
          <div class="min-w-0">
            <div class="text-sm font-medium text-admin-accent truncate">{{ u.title }}</div>
            <div class="text-xs text-admin-muted">{{ u.space }} / {{ u.category }} / {{ u.slug }}</div>
          </div>
        </a>
      </div>
    </BaseModal>

    <!-- Delete confirmation modal -->
    <ConfirmModal
      v-if="confirmDelete && selected"
      title="Delete file"
      :message="usage.length > 0
        ? `'${selected.filename}' is referenced in ${usage.length} post${usage.length === 1 ? '' : 's'}. Deleting it will break those references. This cannot be undone.`
        : `Delete '${selected.filename}'? This cannot be undone.`"
      confirm-label="Delete"
      :loading="deleting"
      @confirm="executeDelete"
      @cancel="confirmDelete = false"
    />

    <!-- Bulk delete confirmation modal -->
    <ConfirmModal
      v-if="confirmBulkDelete"
      title="Delete files"
      :message="`Delete ${bulkSelected.size} file${bulkSelected.size === 1 ? '' : 's'}? This cannot be undone.`"
      confirm-label="Delete all"
      :loading="bulkDeleting"
      @confirm="executeBulkDelete"
      @cancel="confirmBulkDelete = false"
    />

    <!-- Bulk move modal -->
    <BaseModal
      v-if="showBulkMoveModal"
      title="Move files to space"
      @close="showBulkMoveModal = false"
    >
      <div class="px-5 py-4">
        <p class="text-sm text-admin-muted mb-3">
          Move {{ bulkSelected.size }} file{{ bulkSelected.size === 1 ? '' : 's' }} to:
        </p>
        <select
          v-model="bulkMoveTarget"
          class="input-base w-full text-sm"
        >
          <option value="">Shared (root)</option>
          <option v-for="s in spaces" :key="s.slug" :value="s.slug">{{ s.name }}</option>
        </select>
      </div>
      <template #footer>
        <button
          class="btn-secondary"
          :disabled="bulkMoving"
          @click="showBulkMoveModal = false"
        >
          Cancel
        </button>
        <button
          class="btn-primary"
          :disabled="bulkMoving"
          @click="executeBulkMove"
        >
          {{ bulkMoving ? 'Moving...' : 'Move' }}
        </button>
      </template>
    </BaseModal>

    <!-- Single-file move modal -->
    <BaseModal
      v-if="showSingleMoveModal && selected"
      title="Move file to space"
      @close="showSingleMoveModal = false"
    >
      <div class="px-5 py-4">
        <p class="text-sm text-admin-muted mb-1">
          Move <strong class="font-mono text-xs">{{ selected.filename }}</strong> to:
        </p>
        <select
          v-model="singleMoveTarget"
          class="input-base w-full text-sm mt-2"
        >
          <option value="">Shared (root)</option>
          <option v-for="s in spaces" :key="s.slug" :value="s.slug">{{ s.name }}</option>
        </select>
      </div>
      <template #footer>
        <button
          class="btn-secondary"
          :disabled="bulkMoving"
          @click="showSingleMoveModal = false"
        >
          Cancel
        </button>
        <button
          class="btn-primary"
          :disabled="bulkMoving"
          @click="executeSingleMove"
        >
          {{ bulkMoving ? 'Moving...' : 'Move' }}
        </button>
      </template>
    </BaseModal>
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
.slide-up-enter-active,
.slide-up-leave-active {
  transition: all 0.2s ease;
}
.slide-up-enter-from,
.slide-up-leave-to {
  opacity: 0;
  transform: translateX(-50%) translateY(16px);
}

/* Zoom slider — thin white track */
.preview-zoom-slider {
  -webkit-appearance: none;
  appearance: none;
  height: 3px;
  background: rgba(255, 255, 255, 0.2);
  border-radius: 2px;
  outline: none;
}
.preview-zoom-slider::-webkit-slider-thumb {
  -webkit-appearance: none;
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: var(--admin-surface);
  cursor: pointer;
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.3);
}
.preview-zoom-slider::-moz-range-thumb {
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: var(--admin-surface);
  cursor: pointer;
  border: none;
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.3);
}
</style>
