<script setup lang="ts">
import { computed } from 'vue'
import type { MediaEntry } from '../../api/types'
import { uploadMedia } from '../../api/client'

const props = defineProps<{
  body: string
  mediaItems: MediaEntry[]
  loading: boolean
}>()

const emit = defineEmits<{
  'insert': [url: string]
  'find': [media: MediaEntry]
  'media-changed': []
}>()

const postMediaRefs = computed(() => {
  const patterns = [
    /media\("([^"]+)"\)/g,
    /web-img\("([^"]+)"\)/g,
    /image\("([^"]+)"\)/g,
  ]
  const refs = new Set<string>()
  for (const pattern of patterns) {
    for (const match of props.body.matchAll(pattern)) {
      refs.add(match[1])
    }
  }
  return refs
})

const mediaInPost = computed(() =>
  props.mediaItems.filter(m =>
    postMediaRefs.value.has(m.url) || postMediaRefs.value.has(m.name)
  )
)

const mediaAvailable = computed(() =>
  props.mediaItems.filter(m =>
    !postMediaRefs.value.has(m.url) && !postMediaRefs.value.has(m.name)
  )
)

async function handleUpload(event: Event) {
  const input = event.target as HTMLInputElement
  if (!input.files?.length) return
  try {
    const entries = await uploadMedia(input.files)
    if (entries.length > 0) {
      emit('insert', entries[0].url)
    }
    emit('media-changed')
  } catch { /* ignore */ }
  input.value = ''
}
</script>

<template>
  <div class="w-80 border-l border-gray-200 bg-white flex flex-col shrink-0">
    <div class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 flex items-center gap-2 shrink-0">
      Post Media
      <span v-if="loading" class="text-amber-500">Loading...</span>
    </div>

    <div v-if="loading" class="flex-1 flex items-center justify-center">
      <span class="text-xs text-gray-400">Loading media...</span>
    </div>

    <div v-else class="flex-1 overflow-y-auto p-3">
      <!-- Referenced in this post -->
      <div v-if="mediaInPost.length > 0" class="mb-4">
        <div class="text-[10px] text-gray-400 uppercase tracking-wide mb-2">In this post ({{ mediaInPost.length }})</div>
        <div class="grid gap-2" style="grid-template-columns: repeat(auto-fill, minmax(90px, 1fr))">
          <div
            v-for="file in mediaInPost"
            :key="file.name"
            class="rounded border border-indigo-200 bg-indigo-50/30 overflow-hidden cursor-pointer hover:border-indigo-400 transition-all"
            title="Click to find in editor"
            @click="emit('find', file)"
          >
            <div class="aspect-square bg-gray-50 flex items-center justify-center overflow-hidden">
              <img
                v-if="/\.(jpg|jpeg|png|gif|svg|webp|avif|ico)$/i.test(file.name)"
                :src="file.url"
                :alt="file.name"
                class="w-full h-full object-cover"
                loading="lazy"
              >
              <div v-else class="i-carbon-document text-2xl text-gray-300"></div>
            </div>
            <div class="px-1.5 py-1">
              <div class="text-[9px] text-gray-600 truncate">{{ file.name }}</div>
            </div>
          </div>
        </div>
      </div>

      <!-- Available (not referenced) -->
      <div v-if="mediaAvailable.length > 0">
        <div class="text-[10px] text-gray-400 uppercase tracking-wide mb-2">Available ({{ mediaAvailable.length }})</div>
        <div class="grid gap-2" style="grid-template-columns: repeat(auto-fill, minmax(90px, 1fr))">
          <div
            v-for="file in mediaAvailable"
            :key="file.name"
            class="rounded border border-gray-200 overflow-hidden cursor-pointer hover:border-indigo-400 hover:shadow-sm transition-all"
            title="Click to insert"
            @click="emit('insert', file.url)"
          >
            <div class="aspect-square bg-gray-50 flex items-center justify-center overflow-hidden">
              <img
                v-if="/\.(jpg|jpeg|png|gif|svg|webp|avif|ico)$/i.test(file.name)"
                :src="file.url"
                :alt="file.name"
                class="w-full h-full object-cover"
                loading="lazy"
              >
              <div v-else class="i-carbon-document text-2xl text-gray-300"></div>
            </div>
            <div class="px-1.5 py-1">
              <div class="text-[9px] text-gray-600 truncate">{{ file.name }}</div>
            </div>
          </div>
        </div>
      </div>

      <div v-if="!loading && mediaItems.length === 0" class="text-xs text-gray-400 text-center py-8">
        No media uploaded yet.
      </div>

      <!-- Upload button -->
      <div class="mt-4">
        <label class="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs rounded-md border border-gray-300 text-gray-600 bg-white hover:bg-gray-50 cursor-pointer transition-colors">
          <div class="i-carbon-upload text-sm"></div>
          Upload
          <input type="file" class="hidden" multiple accept="image/*,video/*" @change="handleUpload">
        </label>
      </div>
    </div>
  </div>
</template>
