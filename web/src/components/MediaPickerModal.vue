<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { listMedia } from '../api/client'
import type { MediaEntry } from '../api/types'

const emit = defineEmits<{
  select: [url: string]
  close: []
}>()

const files = ref<MediaEntry[]>([])
const loading = ref(true)
const error = ref('')
const search = ref('')

onMounted(async () => {
  try {
    files.value = await listMedia()
  } catch (e: any) {
    error.value = e.message || 'Failed to load media'
  } finally {
    loading.value = false
  }
})

const imageFiles = computed(() => {
  return files.value.filter(f => {
    if (!/\.(jpg|jpeg|png|gif|svg|webp|avif|ico)$/i.test(f.name)) return false
    if (search.value) {
      const q = search.value.toLowerCase()
      if (!f.name.toLowerCase().includes(q)) return false
    }
    return true
  })
})

function selectFile(file: MediaEntry) {
  emit('select', `url(${file.url})`)
}
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-[9998] flex items-center justify-center" @mousedown.self="emit('close')">
      <!-- Backdrop -->
      <div class="absolute inset-0 bg-black/40"></div>

      <!-- Modal -->
      <div class="relative bg-white rounded-lg shadow-xl w-[640px] max-h-[80vh] flex flex-col">
        <!-- Header -->
        <div class="px-5 py-3 border-b border-gray-200 flex items-center gap-3 shrink-0">
          <h2 class="text-sm font-semibold text-gray-900">Select Image</h2>
          <div class="flex-1"></div>
          <button
            class="text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-1"
            @click="emit('close')"
          >
            <div class="i-carbon-close text-lg"></div>
          </button>
        </div>

        <!-- Search -->
        <div class="px-5 py-3 border-b border-gray-100 shrink-0">
          <input
            v-model="search"
            type="text"
            placeholder="Search images..."
            class="w-full px-2.5 py-1.5 text-xs rounded border border-gray-300 bg-white outline-none focus:border-indigo-400"
          >
        </div>

        <!-- Error -->
        <div v-if="error" class="px-5 py-2 bg-red-50 text-red-700 text-xs border-b border-red-200">
          {{ error }}
        </div>

        <!-- Body -->
        <div class="flex-1 overflow-y-auto p-5">
          <div v-if="loading" class="text-xs text-gray-400 text-center py-8">Loading media...</div>
          <div v-else-if="imageFiles.length === 0" class="text-xs text-gray-400 text-center py-8">
            No images found. Upload images from the Media page first.
          </div>
          <div v-else class="grid gap-3" style="grid-template-columns: repeat(auto-fill, minmax(120px, 1fr))">
            <div
              v-for="file in imageFiles"
              :key="file.name"
              class="rounded-lg border border-gray-200 overflow-hidden cursor-pointer hover:border-indigo-400 hover:shadow-sm transition-all"
              @click="selectFile(file)"
            >
              <div class="aspect-square bg-gray-50 flex items-center justify-center overflow-hidden">
                <img
                  :src="file.url"
                  :alt="file.name"
                  class="w-full h-full object-cover"
                  loading="lazy"
                >
              </div>
              <div class="px-2 py-1.5">
                <div class="text-[10px] text-gray-700 truncate">{{ file.name }}</div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>
