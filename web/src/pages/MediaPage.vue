<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { listMedia, uploadMedia, deleteMedia, listSubblogs, listCategories } from '../api/client'
import type { MediaEntry, SubblogInfo, CategoryInfo } from '../api/types'

const files = ref<MediaEntry[]>([])
const loading = ref(true)
const error = ref('')

// Filters
const search = ref('')
const filterSubblog = ref('')

// Upload state
const showUpload = ref(false)
const uploadSubblog = ref('')
const uploadCategory = ref('')
const uploading = ref(false)
const fileInputRef = ref<HTMLInputElement | null>(null)

// Selection
const selected = ref<MediaEntry | null>(null)
const copied = ref(false)

// Dropdown data
const allSubblogs = ref<SubblogInfo[]>([])
const uploadCategories = ref<CategoryInfo[]>([])

onMounted(async () => {
  try {
    const [m, s] = await Promise.all([listMedia(), listSubblogs()])
    files.value = m
    allSubblogs.value = s
  } catch (e: any) {
    error.value = e.message || 'Failed to load'
  } finally {
    loading.value = false
  }
})

const filteredFiles = computed(() => {
  return files.value.filter(f => {
    if (search.value) {
      const q = search.value.toLowerCase()
      if (!f.name.toLowerCase().includes(q)) return false
    }
    if (filterSubblog.value && f.subblog !== filterSubblog.value) return false
    return true
  })
})

const uniqueSubblogs = computed(() => {
  const set = new Set(files.value.map(f => f.subblog))
  return [...set].sort()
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
  selected.value = selected.value?.path === file.path ? null : file
  copied.value = false
}

function copySnippet() {
  if (!selected.value) return
  const snippet = `#web-img("${selected.value.name}")`
  navigator.clipboard.writeText(snippet)
  copied.value = true
  setTimeout(() => { copied.value = false }, 2000)
}

// Upload flow
async function onUploadSubblogChange(sb: string) {
  uploadSubblog.value = sb
  uploadCategory.value = ''
  if (sb) {
    try {
      uploadCategories.value = await listCategories(sb)
    } catch {
      uploadCategories.value = []
    }
  } else {
    uploadCategories.value = []
  }
}

function triggerFileInput() {
  fileInputRef.value?.click()
}

async function handleFileSelect(e: Event) {
  const input = e.target as HTMLInputElement
  if (!input.files?.length || !uploadSubblog.value || !uploadCategory.value) return

  uploading.value = true
  error.value = ''
  try {
    const uploaded = await uploadMedia(uploadSubblog.value, uploadCategory.value, input.files)
    files.value.push(...uploaded)
    files.value.sort((a, b) => a.name.localeCompare(b.name))
    showUpload.value = false
    uploadSubblog.value = ''
    uploadCategory.value = ''
  } catch (e: any) {
    error.value = e.message || 'Upload failed'
  } finally {
    uploading.value = false
    input.value = ''
  }
}

async function handleDelete() {
  if (!selected.value) return
  if (!confirm(`Delete "${selected.value.name}"?`)) return

  try {
    await deleteMedia(selected.value.subblog, selected.value.category, selected.value.name)
    files.value = files.value.filter(f => f.path !== selected.value!.path)
    selected.value = null
  } catch (e: any) {
    error.value = e.message || 'Delete failed'
  }
}
</script>

<template>
  <div class="px-8 py-5 bg-white border-b border-gray-200 flex items-center gap-4 shrink-0">
    <h1 class="text-xl font-semibold text-gray-900">Media</h1>
    <span v-if="!loading" class="text-sm text-gray-400">{{ files.length }} files</span>
    <div class="flex-1"></div>
    <button
      class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors flex items-center gap-1.5"
      @click="showUpload = !showUpload"
    >
      <div class="i-carbon-upload text-base"></div>
      Upload
    </button>
  </div>

  <div class="flex-1 overflow-y-auto p-8">
    <!-- Error -->
    <div v-if="error" class="mb-4 px-4 py-3 rounded-lg bg-red-50 text-red-700 text-sm flex items-center gap-2">
      {{ error }}
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="error = ''">dismiss</button>
    </div>

    <!-- Upload panel -->
    <div v-if="showUpload" class="mb-5 p-4 bg-white rounded-lg border border-gray-200">
      <div class="text-sm font-medium text-gray-700 mb-3">Upload files</div>
      <div class="flex items-end gap-3">
        <div>
          <label class="block text-xs text-gray-500 mb-0.5">Subblog</label>
          <select
            :value="uploadSubblog"
            @change="onUploadSubblogChange(($event.target as HTMLSelectElement).value)"
            class="px-2.5 py-1.5 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400"
          >
            <option value="">Select...</option>
            <option v-for="sb in allSubblogs" :key="sb.slug" :value="sb.slug">{{ sb.name }}</option>
          </select>
        </div>
        <div>
          <label class="block text-xs text-gray-500 mb-0.5">Category</label>
          <select
            v-model="uploadCategory"
            :disabled="!uploadSubblog"
            class="px-2.5 py-1.5 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400 disabled:opacity-50"
          >
            <option value="">Select...</option>
            <option v-for="cat in uploadCategories" :key="cat.slug" :value="cat.slug">{{ cat.name }}</option>
          </select>
        </div>
        <button
          class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
          :disabled="!uploadSubblog || !uploadCategory || uploading"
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
        class="px-3 py-1.5 text-sm rounded-md border border-gray-300 bg-white w-56 outline-none focus:border-indigo-400"
      >
      <select
        v-model="filterSubblog"
        class="px-3 py-1.5 text-sm rounded-md border border-gray-300 bg-white outline-none focus:border-indigo-400"
      >
        <option value="">All subblogs</option>
        <option v-for="sb in uniqueSubblogs" :key="sb" :value="sb">{{ sb }}</option>
      </select>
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
            :key="file.path"
            class="bg-white rounded-lg border overflow-hidden cursor-pointer transition-all"
            :class="selected?.path === file.path
              ? 'border-indigo-400 shadow-md'
              : 'border-gray-200 hover:border-gray-300 hover:shadow-sm'"
            @click="selectFile(file)"
          >
            <!-- Thumbnail area -->
            <div class="aspect-square bg-gray-50 flex items-center justify-center text-2xl text-gray-300">
              <template v-if="isImage(file.name)">
                <div class="i-carbon-image text-3xl"></div>
              </template>
              <template v-else>
                <div class="i-carbon-document text-3xl"></div>
              </template>
            </div>
            <!-- Info -->
            <div class="p-2.5">
              <div class="text-xs font-medium text-gray-900 truncate">{{ file.name }}</div>
              <div class="text-[10px] text-gray-400 mt-0.5">{{ file.subblog }}/{{ file.category }}</div>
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
        <div class="aspect-square bg-gray-50 rounded-md flex items-center justify-center text-4xl text-gray-300 mb-3">
          <div :class="isImage(selected.name) ? 'i-carbon-image' : 'i-carbon-document'" class="text-5xl"></div>
        </div>

        <div class="text-sm font-medium text-gray-900 break-all">{{ selected.name }}</div>
        <div class="text-xs text-gray-400 mt-1">{{ selected.subblog }}/{{ selected.category }}</div>
        <div class="text-xs text-gray-400">{{ formatSize(selected.size) }}</div>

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
          @click="handleDelete"
        >
          Delete
        </button>
      </div>
    </div>
  </div>
</template>
