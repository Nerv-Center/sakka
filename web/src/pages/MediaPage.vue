<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { listAdminMedia, getMediaUsage, uploadMedia, deleteMedia } from '../api/client'
import type { AdminMediaEntry, MediaUsage } from '../api/types'
import PageHeader from '../components/ui/PageHeader.vue'
import ErrorBanner from '../components/ui/ErrorBanner.vue'
import ConfirmModal from '../components/ui/ConfirmModal.vue'
import BaseModal from '../components/ui/BaseModal.vue'
import LoadingPlaceholder from '../components/ui/LoadingPlaceholder.vue'
import EmptyState from '../components/ui/EmptyState.vue'
import { usePageLoad } from '../composables/usePageLoad'
import { classifyMedia, mediaIcon, fileExtension, isPreviewable, type MediaCategory } from '../utils/mediaTypes'

const files = ref<AdminMediaEntry[]>([])
const error = ref('')

// Filters
const search = ref('')
const showSystem = ref(false)
const activeType = ref<MediaCategory | 'all'>('all')
const sortBy = ref<'date' | 'name' | 'size'>('date')
const sortAsc = ref(false)

// Upload state
const showUpload = ref(false)
const uploading = ref(false)
const fileInputRef = ref<HTMLInputElement | null>(null)

// Drag-and-drop
const dragging = ref(false)
let dragCounter = 0

// Selection
const selected = ref<AdminMediaEntry | null>(null)

// Usage
const usage = ref<MediaUsage[]>([])
const usageLoading = ref(false)
const showUsageModal = ref(false)

// Preview modal
const showPreview = ref(false)

// Delete
const confirmDelete = ref(false)
const deleting = ref(false)

const { loading } = usePageLoad(async () => {
  files.value = await listAdminMedia()
}, error)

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

  // Type filter
  if (activeType.value !== 'all') {
    result = result.filter(f => classifyMedia(f.filename) === activeType.value)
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

function selectFile(file: AdminMediaEntry) {
  selected.value = selected.value?.filename === file.filename ? null : file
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

async function onDrop(e: DragEvent) {
  e.preventDefault()
  dragCounter = 0
  dragging.value = false

  const dt = e.dataTransfer
  if (!dt?.files.length) return

  uploading.value = true
  error.value = ''
  try {
    await uploadMedia(dt.files)
    // Re-fetch admin list to get full metadata
    files.value = await listAdminMedia()
  } catch (e: any) {
    error.value = e.message || 'Upload failed'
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
    await uploadMedia(input.files)
    files.value = await listAdminMedia()
    showUpload.value = false
  } catch (e: any) {
    error.value = e.message || 'Upload failed'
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
    selected.value = null
    confirmDelete.value = false
  } catch (e: any) {
    error.value = e.message || 'Delete failed'
  } finally {
    deleting.value = false
  }
}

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
        class="fixed inset-0 z-50 flex items-center justify-center bg-indigo-500/10 backdrop-blur-[2px] pointer-events-none"
      >
        <div class="bg-white rounded-xl shadow-lg px-8 py-6 text-center border-2 border-dashed border-indigo-400">
          <div class="i-carbon-upload text-3xl text-indigo-500 mx-auto mb-2"></div>
          <div class="text-sm font-medium text-gray-700">Drop files to upload</div>
        </div>
      </div>
    </Transition>

    <PageHeader title="Media" :count="`${files.length} files`">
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

    <div class="flex-1 overflow-y-auto p-8">
      <!-- Error -->
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Upload panel -->
      <div v-if="showUpload" class="mb-5 p-4 bg-white rounded-lg border border-gray-200">
        <div class="text-sm font-medium text-gray-700 mb-3">Upload files</div>
        <div class="flex items-end gap-3">
          <button
            class="btn-primary"
            :disabled="uploading"
            @click="triggerFileInput"
          >
            {{ uploading ? 'Uploading...' : 'Choose Files' }}
          </button>
          <button
            class="px-3 py-1.5 text-sm rounded-md border border-gray-300 text-gray-600 hover:bg-gray-50 transition-colors"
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

      <!-- Filters -->
      <div class="flex items-center gap-3 mb-5 flex-wrap">
        <input
          v-model="search"
          type="text"
          placeholder="Search files..."
          class="input-base w-56"
        >
        <div class="flex gap-1">
          <button
            v-for="t in typeFilters"
            :key="t.key"
            class="px-2.5 py-1 text-[11px] font-medium rounded-full border transition-all cursor-pointer"
            :class="activeType === t.key
              ? 'bg-indigo-600 text-white border-indigo-600'
              : 'bg-white text-gray-500 border-gray-200 hover:border-indigo-300 hover:text-indigo-600'"
            @click="activeType = t.key"
          >
            {{ t.label }} <span class="opacity-60">{{ t.count }}</span>
          </button>
        </div>
        <div class="ml-auto flex items-center gap-3">
          <label
            v-if="systemCount > 0"
            class="flex items-center gap-1.5 text-[11px] text-gray-500 cursor-pointer select-none"
          >
            <input
              v-model="showSystem"
              type="checkbox"
              class="accent-indigo-600"
            >
            System files <span class="text-gray-300">({{ systemCount }})</span>
          </label>
          <div class="flex items-center gap-1.5">
            <button
              v-for="s in (['date', 'name', 'size'] as const)"
              :key="s"
              class="px-2 py-1 text-[11px] font-medium rounded border transition-all cursor-pointer"
              :class="sortBy === s
                ? 'bg-gray-100 text-gray-800 border-gray-300'
                : 'bg-white text-gray-400 border-gray-200 hover:text-gray-600'"
              @click="toggleSort(s)"
            >
              {{ s.charAt(0).toUpperCase() + s.slice(1) }}
              <template v-if="sortBy === s">{{ sortAsc ? '↑' : '↓' }}</template>
            </button>
          </div>
        </div>
      </div>

      <!-- Loading -->
      <LoadingPlaceholder v-if="loading" text="Loading media..." />

      <!-- Empty -->
      <EmptyState v-else-if="filteredFiles.length === 0 && !error">
        <template v-if="files.length === 0">No media files yet. Upload your first one!</template>
        <template v-else>No files match your filters.</template>
      </EmptyState>

      <!-- Grid + Detail -->
      <div v-else class="flex gap-6">
        <!-- Media grid -->
        <div class="flex-1 min-w-0">
          <div class="grid gap-3" style="grid-template-columns: repeat(auto-fill, minmax(150px, 1fr))">
            <div
              v-for="file in filteredFiles"
              :key="file.filename"
              class="bg-white rounded-lg border overflow-hidden cursor-pointer transition-all"
              :class="selected?.filename === file.filename
                ? 'border-indigo-400 shadow-md'
                : 'border-gray-200 hover:border-gray-300 hover:shadow-sm'"
              @click="selectFile(file)"
            >
              <!-- Thumbnail area -->
              <div class="aspect-square bg-gray-50 flex items-center justify-center overflow-hidden relative">
                <template v-if="isImage(file.filename)">
                  <img :src="file.url" :alt="file.filename" class="w-full h-full object-cover" loading="lazy">
                </template>
                <template v-else>
                  <div class="flex flex-col items-center gap-1.5">
                    <div :class="mediaIcon(classifyMedia(file.filename))" class="text-3xl text-gray-300"></div>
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
              </div>
              <!-- Info -->
              <div class="p-2.5">
                <div class="text-xs font-medium text-gray-900 truncate">{{ file.filename }}</div>
                <div class="text-[10px] text-gray-400">{{ formatSize(file.size) }}</div>
              </div>
            </div>
          </div>
        </div>

        <!-- Detail panel -->
        <div
          v-if="selected"
          class="w-[260px] shrink-0 bg-white rounded-lg border border-gray-200 p-4 self-start sticky top-0"
        >
          <!-- Preview -->
          <div
            class="aspect-square bg-gray-50 rounded-md flex items-center justify-center overflow-hidden mb-3 relative group"
            :class="isPreviewable(selected.filename) ? 'cursor-pointer' : ''"
            @click="isPreviewable(selected.filename) && (showPreview = true)"
          >
            <template v-if="isImage(selected.filename)">
              <img :src="selected.url" :alt="selected.filename" class="w-full h-full object-cover">
            </template>
            <template v-else-if="isVideo(selected.filename)">
              <video :src="selected.url" class="w-full h-full object-contain bg-black rounded-md" muted></video>
            </template>
            <template v-else>
              <div :class="mediaIcon(classifyMedia(selected.filename))" class="text-5xl text-gray-300"></div>
            </template>
            <!-- Expand hint for previewable files -->
            <div
              v-if="isPreviewable(selected.filename)"
              class="absolute bottom-2 right-2 w-7 h-7 rounded bg-black/50 text-white flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity"
            >
              <div class="i-carbon-maximize text-sm"></div>
            </div>
          </div>

          <!-- Filename -->
          <div class="text-[13px] font-semibold text-gray-900 break-all">{{ selected.filename }}</div>

          <!-- Metadata -->
          <div class="mt-2 space-y-0">
            <div class="flex justify-between text-[11px] py-1 border-b border-gray-100">
              <span class="text-gray-400">Type</span>
              <span class="text-gray-700 font-medium">{{ selected.content_type }}</span>
            </div>
            <div class="flex justify-between text-[11px] py-1 border-b border-gray-100">
              <span class="text-gray-400">Size</span>
              <span class="text-gray-700 font-medium">{{ formatSize(selected.size) }}</span>
            </div>
            <div class="flex justify-between text-[11px] py-1 border-b border-gray-100">
              <span class="text-gray-400">Uploaded</span>
              <span class="text-gray-700 font-medium">{{ formatDate(selected.uploaded_at) }}</span>
            </div>
            <div class="flex justify-between text-[11px] py-1 border-b border-gray-100">
              <span class="text-gray-400">By</span>
              <span class="text-gray-700 font-medium">{{ selected.uploaded_by_name || '—' }}</span>
            </div>
          </div>

          <!-- Usage -->
          <div class="mt-3">
            <div v-if="usageLoading" class="text-[11px] text-gray-400 italic">Scanning usage...</div>
            <template v-else>
              <div class="text-[11px] font-semibold text-gray-700 mb-1">
                {{ usage.length === 0 ? 'Not used in any posts' : `Used in ${usage.length} post${usage.length === 1 ? '' : 's'}` }}
              </div>
              <ul v-if="usage.length > 0" class="list-none p-0 m-0">
                <li
                  v-for="u in usage.slice(0, 2)"
                  :key="`${u.space}/${u.category}/${u.slug}`"
                  class="text-[11px] text-indigo-600 py-0.5 truncate"
                >
                  <span class="text-gray-300 mr-1.5">&bull;</span>{{ u.title }}
                </li>
              </ul>
              <button
                v-if="usage.length > 2"
                class="text-[10px] text-indigo-600 hover:underline mt-0.5 pl-3 cursor-pointer bg-transparent border-0 p-0"
                @click="showUsageModal = true"
              >
                and {{ usage.length - 2 }} more...
              </button>
            </template>
          </div>

          <!-- Usage warning + Delete -->
          <div
            v-if="usage.length > 0"
            class="mt-3 text-[10px] text-red-600 bg-red-50 px-2.5 py-1.5 rounded"
          >
            Referenced in {{ usage.length }} post{{ usage.length === 1 ? '' : 's' }} — deletion will break {{ usage.length === 1 ? 'that reference' : 'those references' }}.
          </div>
          <button
            class="mt-3 w-full px-3 py-1.5 text-sm rounded-md border border-gray-300 text-red-500 hover:bg-red-50 hover:border-red-300 transition-colors cursor-pointer"
            @click="confirmDelete = true"
          >
            Delete
          </button>
        </div>
      </div>
    </div>

    <!-- Preview modal -->
    <Teleport to="body">
      <Transition name="fade">
        <div
          v-if="showPreview && selected"
          class="fixed inset-0 z-[9999] flex items-center justify-center bg-black/75 backdrop-blur-sm"
          @click.self="showPreview = false"
        >
          <div class="relative max-w-[90vw] max-h-[85vh] rounded-lg overflow-hidden shadow-2xl">
            <img
              v-if="isImage(selected.filename)"
              :src="selected.url"
              :alt="selected.filename"
              class="block max-w-[90vw] max-h-[85vh] object-contain"
            >
            <video
              v-else-if="isVideo(selected.filename)"
              :src="selected.url"
              controls
              autoplay
              class="block max-w-[90vw] max-h-[85vh] bg-black rounded-lg"
            ></video>
            <audio
              v-else-if="isAudio(selected.filename)"
              :src="selected.url"
              controls
              autoplay
              class="block w-[400px] max-w-[90vw] m-8"
            ></audio>
            <button
              class="absolute top-3 right-3 w-8 h-8 rounded-full bg-black/60 text-white border-none text-lg cursor-pointer flex items-center justify-center hover:bg-black/80"
              @click="showPreview = false"
            >
              &times;
            </button>
            <div class="absolute bottom-0 left-0 right-0 px-4 py-3 bg-gradient-to-t from-black/70 text-white text-sm font-medium">
              {{ selected.filename }} — {{ formatSize(selected.size) }}
            </div>
          </div>
        </div>
      </Transition>
    </Teleport>

    <!-- Usage modal -->
    <BaseModal
      v-if="showUsageModal && selected"
      :title="`${selected.filename} — used in ${usage.length} posts`"
      width="480px"
      @close="showUsageModal = false"
    >
      <div class="px-5 py-3 overflow-y-auto max-h-[60vh]">
        <div
          v-for="u in usage"
          :key="`${u.space}/${u.category}/${u.slug}`"
          class="flex items-center gap-3 py-2.5 border-b border-gray-100 last:border-b-0"
        >
          <div class="min-w-0">
            <div class="text-sm font-medium text-gray-900 truncate">{{ u.title }}</div>
            <div class="text-xs text-gray-400">{{ u.space }} / {{ u.category }} / {{ u.slug }}</div>
          </div>
        </div>
      </div>
    </BaseModal>

    <!-- Delete confirmation modal -->
    <ConfirmModal
      v-if="confirmDelete && selected"
      title="Delete file"
      :message="usage.length > 0
        ? `'${selected.filename}' is referenced in ${usage.length} post${usage.length === 1 ? '' : 's'}. Deleting it will break those references. This cannot be undone.`
        : `Are you sure you want to delete '${selected.filename}'? This cannot be undone.`"
      confirm-label="Delete"
      :loading="deleting"
      @confirm="executeDelete"
      @close="confirmDelete = false"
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
</style>
