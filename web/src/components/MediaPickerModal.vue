<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { listMedia } from '@/api/client'
import type { MediaEntry } from '@/api/types'
import { isImageFile } from '@/utils/mediaTypes'
import BaseModal from './ui/BaseModal.vue'
import { toErrorMessage } from '@/utils/error'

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
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to load media')
  } finally {
    loading.value = false
  }
})

const imageFiles = computed(() => {
  return files.value.filter(f => {
    if (!isImageFile(f.name)) return false
    if (search.value) {
      const q = search.value.toLowerCase()
      if (!f.name.toLowerCase().includes(q)) return false
    }
    return true
  })
})

function selectFile(file: MediaEntry) {
  emit('select', file.url)
}
</script>

<template>
  <BaseModal title="Select Image" width="640px" max-height="80vh" @close="emit('close')">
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
  </BaseModal>
</template>
