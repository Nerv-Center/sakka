<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { listMedia, uploadMedia, deleteMedia } from '../api/client'
import type { MediaEntry } from '../api/types'
import PageHeader from '../components/ui/PageHeader.vue'
import ErrorBanner from '../components/ui/ErrorBanner.vue'
import ConfirmModal from '../components/ui/ConfirmModal.vue'

const files = ref<MediaEntry[]>([])
const loading = ref(true)
const error = ref('')

// Filters
const search = ref('')

// Upload state
const showUpload = ref(false)
const uploading = ref(false)
const fileInputRef = ref<HTMLInputElement | null>(null)

// Drag-and-drop
const dragging = ref(false)
let dragCounter = 0

// Selection
const selected = ref<MediaEntry | null>(null)
const copied = ref(false)

onMounted(async () => {
  try {
    files.value = await listMedia()
  } catch (e: any) {
    error.value = e.message || 'Failed to load'
  } finally {
    loading.value = false
  }
})

function onDragEnter(e: DragEvent) {
  e.preventDefault()
  dragCounter++
  if (e.dataTransfer?.types.includes('Files')) {
    dragging.value = true
  }
}

function onDragLeave(e: DragEvent) {
  e.preventDefault()
  dragCounter--
  if (dragCounter <= 0) {
    dragCounter = 0
    dragging.value = false
  }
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
    const uploaded = await uploadMedia(dt.files)
    files.value.push(...uploaded)
    files.value.sort((a, b) => a.name.localeCompare(b.name))
  } catch (e: any) {
    error.value = e.message || 'Upload failed'
  } finally {
    uploading.value = false
  }
}

const filteredFiles = computed(() => {
  return files.value.filter(f => {
    if (search.value) {
      const q = search.value.toLowerCase()
      if (!f.name.toLowerCase().includes(q)) return false
    }
    return true
  })
})

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

function isImage(name: string): boolean {
  return /\.(jpg|jpeg|png|gif|svg|webp|avif|ico)$/i.test(name)
}

function selectFile(file: MediaEntry) {
  selected.value = selected.value?.name === file.name ? null : file
  copied.value = false
}

function copySnippet() {
  if (!selected.value) return
  const snippet = `#web-img("${selected.value.name}")`
  navigator.clipboard.writeText(snippet)
  copied.value = true
  setTimeout(() => { copied.value = false }, 2000)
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
    const uploaded = await uploadMedia(input.files)
    files.value.push(...uploaded)
    files.value.sort((a, b) => a.name.localeCompare(b.name))
    showUpload.value = false
  } catch (e: any) {
    error.value = e.message || 'Upload failed'
  } finally {
    uploading.value = false
    input.value = ''
  }
}

const confirmDelete = ref(false)
const deleting = ref(false)

async function executeDelete() {
  if (!selected.value) return
  deleting.value = true
  try {
    await deleteMedia(selected.value.name)
    files.value = files.value.filter(f => f.name !== selected.value!.name)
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
        class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors flex items-center gap-1.5"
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
          class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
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
    <div class="flex items-center gap-3 mb-5">
      <input
        v-model="search"
        type="text"
        placeholder="Search files..."
        class="input-base w-56"
      >
    </div>

    <!-- Loading -->
    <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">Loading media...</div>

    <!-- Empty -->
    <div v-else-if="filteredFiles.length === 0 && !error" class="text-sm text-gray-400 py-12 text-center">
      <template v-if="files.length === 0">No media files yet. Upload your first one!</template>
      <template v-else>No files match your search.</template>
    </div>

    <!-- Grid + Detail -->
    <div v-else class="flex gap-6">
      <!-- Media grid -->
      <div class="flex-1">
        <div class="grid gap-3" style="grid-template-columns: repeat(auto-fill, minmax(160px, 1fr))">
          <div
            v-for="file in filteredFiles"
            :key="file.name"
            class="bg-white rounded-lg border overflow-hidden cursor-pointer transition-all"
            :class="selected?.name === file.name
              ? 'border-indigo-400 shadow-md'
              : 'border-gray-200 hover:border-gray-300 hover:shadow-sm'"
            @click="selectFile(file)"
          >
            <!-- Thumbnail area -->
            <div class="aspect-square bg-gray-50 flex items-center justify-center overflow-hidden">
              <template v-if="isImage(file.name)">
                <img :src="file.url" :alt="file.name" class="w-full h-full object-cover" loading="lazy">
              </template>
              <template v-else>
                <div class="i-carbon-document text-3xl text-gray-300"></div>
              </template>
            </div>
            <!-- Info -->
            <div class="p-2.5">
              <div class="text-xs font-medium text-gray-900 truncate">{{ file.name }}</div>
              <div class="text-[10px] text-gray-400">{{ formatSize(file.size) }}</div>
            </div>
          </div>
        </div>
      </div>

      <!-- Detail panel -->
      <div
        v-if="selected"
        class="w-64 shrink-0 bg-white rounded-lg border border-gray-200 p-4 self-start sticky top-0"
      >
        <div class="aspect-square bg-gray-50 rounded-md flex items-center justify-center overflow-hidden mb-3">
          <template v-if="isImage(selected.name)">
            <img :src="selected.url" :alt="selected.name" class="w-full h-full object-cover">
          </template>
          <template v-else>
            <div class="i-carbon-document text-5xl text-gray-300"></div>
          </template>
        </div>

        <div class="text-sm font-medium text-gray-900 break-all">{{ selected.name }}</div>
        <div class="text-xs text-gray-400 mt-1">{{ formatSize(selected.size) }}</div>

        <!-- Copy snippet -->
        <div v-if="isImage(selected.name)" class="mt-3">
          <label class="block text-xs text-gray-500 mb-1">Typst usage</label>
          <div
            class="px-2.5 py-1.5 bg-gray-50 rounded-md text-xs font-mono text-gray-700 cursor-pointer hover:bg-gray-100 transition-colors"
            @click="copySnippet"
          >
            #web-img("{{ selected.name }}")
            <span class="text-[10px] text-gray-400 ml-1">{{ copied ? 'Copied!' : 'Click to copy' }}</span>
          </div>
        </div>

        <!-- Delete -->
        <button
          class="mt-4 w-full px-3 py-1.5 text-sm rounded-md border border-gray-300 text-red-500 hover:bg-red-50 hover:border-red-300 transition-colors cursor-pointer"
          @click="confirmDelete = true"
        >
          Delete
        </button>
      </div>
    </div>
  </div>

  <!-- Delete confirmation modal -->
  <ConfirmModal
    v-if="confirmDelete && selected"
    title="Delete file"
    :message="`Are you sure you want to delete '${selected.name}'? This cannot be undone.`"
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
