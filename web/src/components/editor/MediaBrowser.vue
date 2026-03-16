<script setup lang="ts">
import { ref, computed } from 'vue'
import type { MediaEntry } from '@/api/types'
import { uploadMedia } from '@/api/client'
import { isImageFile } from '@/utils/mediaTypes'

const props = defineProps<{
  /** All available media items */
  mediaItems: MediaEntry[]
  loading: boolean
  /** Post body for detecting which media is referenced */
  body?: string
  /** Multi-select mode: user picks multiple images (for carousel/compare) */
  multiSelect?: boolean
  /** Minimum number of selections required in multi-select mode */
  minSelect?: number
  /** Label shown at the top */
  title?: string
  /** Current space slug — filters to show space media first */
  space?: string
  /** Snippet type — enables extra options (e.g. fit selector for carousel) */
  snippetType?: 'carousel' | 'compare'
}>()

const emit = defineEmits<{
  /** Single image selected (single-select mode) */
  select: [url: string]
  /** Multiple images selected (multi-select mode) */
  'multi-select': [urls: string[], options?: { fit?: string }]
  /** Find this media in the editor */
  find: [media: MediaEntry]
  /** Media list changed (after upload) */
  'media-changed': []
}>()

const search = ref('')
const selectedUrls = ref<string[]>([])
const mediaTab = ref<'space' | 'all'>(props.space ? 'space' : 'all')
const carouselFit = ref('cover')

// Sections collapsed state
const inPostCollapsed = ref(false)
const availableCollapsed = ref(false)

// Detect which media is referenced in the post body
const postMediaRefs = computed(() => {
  if (!props.body) return new Set<string>()
  const patterns = [/media\("([^"]+)"\)/g, /web-img\("([^"]+)"\)/g, /image\("([^"]+)"\)/g]
  const refs = new Set<string>()
  for (const pattern of patterns) {
    for (const match of props.body.matchAll(pattern)) refs.add(match[1])
  }
  return refs
})

const allFiltered = computed(() => {
  const q = search.value.toLowerCase()
  return props.mediaItems.filter(m => {
    if (q && !m.name.toLowerCase().includes(q)) return false
    return true
  })
})

// Filter by active tab
const visibleMedia = computed(() => {
  if (mediaTab.value === 'all' || !props.space) return allFiltered.value
  return allFiltered.value.filter(m =>
    m.name.startsWith(props.space + '/') || !m.name.includes('/')
  )
})

const mediaInPost = computed(() =>
  visibleMedia.value.filter(m => postMediaRefs.value.has(m.url) || postMediaRefs.value.has(m.name))
)

const mediaAvailable = computed(() =>
  visibleMedia.value.filter(m => !postMediaRefs.value.has(m.url) && !postMediaRefs.value.has(m.name))
)

function handleClick(file: MediaEntry) {
  if (props.multiSelect) {
    const idx = selectedUrls.value.indexOf(file.url)
    if (idx !== -1) {
      selectedUrls.value.splice(idx, 1)
    } else {
      selectedUrls.value.push(file.url)
    }
  } else {
    emit('select', file.url)
  }
}

function confirmMultiSelect() {
  const options = props.snippetType === 'carousel' ? { fit: carouselFit.value } : undefined
  emit('multi-select', [...selectedUrls.value], options)
}

/** Get the 1-based selection order number, or 0 if not selected */
function selectionOrder(url: string): number {
  return selectedUrls.value.indexOf(url) + 1
}

function handleFind(file: MediaEntry) {
  emit('find', file)
}

async function handleUpload(event: Event) {
  const input = event.target as HTMLInputElement
  if (!input.files?.length) return
  try {
    const entries = await uploadMedia(input.files)
    if (entries.length > 0 && !props.multiSelect) {
      emit('select', entries[0].url)
    }
    emit('media-changed')
  } catch { /* ignore */ }
  input.value = ''
}

function isSelected(url: string) {
  return selectedUrls.value.includes(url)
}
</script>

<template>
  <div class="flex flex-col overflow-hidden h-full">
    <!-- Header -->
    <div class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 flex items-center gap-2 shrink-0">
      {{ title || (multiSelect ? 'Select Images' : 'Media') }}
      <span v-if="loading" class="text-amber-500">Loading...</span>
      <span v-if="multiSelect && selectedUrls.length > 0" class="text-indigo-500 font-medium">
        {{ selectedUrls.length }} selected
      </span>
    </div>

    <!-- Space / All tabs -->
    <div v-if="space" class="flex border-b border-gray-200 shrink-0 px-3">
      <button
        class="px-3 py-1.5 text-xs border-b-2 bg-transparent border-none cursor-pointer transition-colors"
        :class="mediaTab === 'space' ? 'border-b-indigo-500 text-indigo-600 font-medium' : 'border-b-transparent text-gray-400 hover:text-gray-600'"
        @click="mediaTab = 'space'"
      >{{ space }}</button>
      <button
        class="px-3 py-1.5 text-xs border-b-2 bg-transparent border-none cursor-pointer transition-colors"
        :class="mediaTab === 'all' ? 'border-b-indigo-500 text-indigo-600 font-medium' : 'border-b-transparent text-gray-400 hover:text-gray-600'"
        @click="mediaTab = 'all'"
      >All Media</button>
    </div>

    <!-- Search -->
    <div class="px-3 py-2 border-b border-gray-100 shrink-0">
      <input
        v-model="search"
        type="text"
        placeholder="Search media..."
        class="w-full px-2 py-1 text-xs rounded border border-gray-200 bg-white outline-none focus:border-indigo-400"
      >
    </div>

    <!-- Body -->
    <div v-if="loading" class="flex-1 flex items-center justify-center">
      <span class="text-xs text-gray-400">Loading media...</span>
    </div>

    <div v-else class="flex-1 overflow-y-auto">
      <!-- In this post (collapsible) -->
      <div v-if="body && mediaInPost.length > 0" class="border-b border-gray-100">
        <button
          class="w-full flex items-center gap-1.5 px-3 py-2 text-[10px] text-gray-400 uppercase tracking-wide bg-transparent border-none cursor-pointer hover:bg-gray-50 transition-colors"
          @click="inPostCollapsed = !inPostCollapsed"
        >
          <div :class="inPostCollapsed ? 'i-carbon-chevron-right' : 'i-carbon-chevron-down'" class="text-[9px]"></div>
          In this post ({{ mediaInPost.length }})
        </button>
        <div v-if="!inPostCollapsed" class="px-3 pb-3">
          <div class="grid gap-2" style="grid-template-columns: repeat(auto-fill, minmax(80px, 1fr))">
            <div
              v-for="file in mediaInPost" :key="file.name"
              class="rounded border overflow-hidden cursor-pointer transition-all"
              :class="isSelected(file.url)
                ? 'border-indigo-500 ring-2 ring-indigo-200'
                : 'border-indigo-200 bg-indigo-50/30 hover:border-indigo-400'"
              @click="multiSelect ? handleClick(file) : handleFind(file)"
            >
              <div class="aspect-square bg-gray-50 flex items-center justify-center overflow-hidden relative">
                <img v-if="isImageFile(file.name)" :src="file.url" :alt="file.name" class="w-full h-full object-cover" loading="lazy">
                <div v-else class="i-carbon-document text-2xl text-gray-300"></div>
                <div v-if="isSelected(file.url)" class="absolute inset-0 bg-indigo-500/20 flex items-center justify-center">
                  <span class="w-6 h-6 rounded-full bg-indigo-500 text-white text-xs font-bold flex items-center justify-center shadow">
                    {{ selectionOrder(file.url) }}
                  </span>
                </div>
              </div>
              <div class="px-1.5 py-1">
                <div class="text-[9px] text-gray-600 truncate">{{ file.name.split('/').pop() }}</div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- Available (collapsible) -->
      <div v-if="mediaAvailable.length > 0">
        <button
          class="w-full flex items-center gap-1.5 px-3 py-2 text-[10px] text-gray-400 uppercase tracking-wide bg-transparent border-none cursor-pointer hover:bg-gray-50 transition-colors"
          @click="availableCollapsed = !availableCollapsed"
        >
          <div :class="availableCollapsed ? 'i-carbon-chevron-right' : 'i-carbon-chevron-down'" class="text-[9px]"></div>
          Available ({{ mediaAvailable.length }})
        </button>
        <div v-if="!availableCollapsed" class="px-3 pb-3">
          <div class="grid gap-2" style="grid-template-columns: repeat(auto-fill, minmax(80px, 1fr))">
            <div
              v-for="file in mediaAvailable" :key="file.name"
              class="rounded border overflow-hidden cursor-pointer transition-all"
              :class="isSelected(file.url)
                ? 'border-indigo-500 ring-2 ring-indigo-200'
                : 'border-gray-200 hover:border-indigo-400 hover:shadow-sm'"
              @click="handleClick(file)"
            >
              <div class="aspect-square bg-gray-50 flex items-center justify-center overflow-hidden relative">
                <img v-if="isImageFile(file.name)" :src="file.url" :alt="file.name" class="w-full h-full object-cover" loading="lazy">
                <div v-else class="i-carbon-document text-2xl text-gray-300"></div>
                <div v-if="isSelected(file.url)" class="absolute inset-0 bg-indigo-500/20 flex items-center justify-center">
                  <span class="w-6 h-6 rounded-full bg-indigo-500 text-white text-xs font-bold flex items-center justify-center shadow">
                    {{ selectionOrder(file.url) }}
                  </span>
                </div>
              </div>
              <div class="px-1.5 py-1">
                <div class="text-[9px] text-gray-600 truncate">{{ file.name.split('/').pop() }}</div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <div v-if="!loading && mediaItems.length === 0" class="text-xs text-gray-400 text-center py-8">
        No media uploaded yet.
      </div>
    </div>

    <!-- Footer: upload + confirm -->
    <div class="px-3 py-2 border-t border-gray-100 flex items-center gap-2 shrink-0">
      <label class="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs rounded-md border border-gray-300 text-gray-600 bg-white hover:bg-gray-50 cursor-pointer transition-colors">
        <div class="i-carbon-upload text-sm"></div>
        Upload
        <input type="file" class="hidden" multiple accept="image/*,video/*" @change="handleUpload">
      </label>
      <!-- Carousel fit selector -->
      <div v-if="snippetType === 'carousel'" class="flex items-center gap-1.5">
        <span class="text-[10px] text-gray-400">Fit</span>
        <div class="flex rounded border border-gray-200 overflow-hidden">
          <button v-for="f in ['cover', 'contain', 'stretch', 'original']" :key="f"
            class="px-2 py-0.5 text-[10px] border-none cursor-pointer transition-colors capitalize"
            :class="carouselFit === f ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-400 hover:bg-gray-50'"
            @click="carouselFit = f"
          >{{ f }}</button>
        </div>
      </div>

      <div class="flex-1"></div>
      <button
        v-if="multiSelect"
        class="px-3 py-1.5 text-xs rounded-md border-none cursor-pointer transition-colors"
        :class="selectedUrls.length >= (minSelect || 2)
          ? 'bg-indigo-500 text-white hover:bg-indigo-600'
          : 'bg-gray-200 text-gray-400 cursor-not-allowed'"
        :disabled="selectedUrls.length < (minSelect || 2)"
        @click="confirmMultiSelect"
      >
        Insert {{ selectedUrls.length }} images
      </button>
    </div>
  </div>
</template>
