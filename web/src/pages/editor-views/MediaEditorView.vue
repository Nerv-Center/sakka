<script setup lang="ts">
import { ref, computed } from 'vue'
import { listMedia, uploadMedia } from '@/api/client'
import type { MediaEntry } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const media = ref<MediaEntry[]>([])
const error = ref('')
const uploading = ref(false)

const { loading } = usePageLoad(async () => {
  media.value = await listMedia()
}, error)

const recent = computed(() =>
  media.value
    .slice()
    .sort((a, b) => a.name.localeCompare(b.name))
    .slice(0, 30),
)

async function handleUpload(e: Event) {
  const input = e.target as HTMLInputElement
  if (!input.files?.length) return
  uploading.value = true
  try {
    const uploaded = await uploadMedia(input.files)
    media.value = [...uploaded, ...media.value]
    input.value = ''
  } catch (err: unknown) {
    error.value = toErrorMessage(err, 'Upload failed')
  } finally {
    uploading.value = false
  }
}

async function copyUrl(item: MediaEntry) {
  try {
    await navigator.clipboard.writeText(item.url)
  } catch {
    // Clipboard may be unavailable (insecure context, permissions); ignore.
  }
}
</script>

<template>
  <PageHeader title="Your media" />

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" text="Loading media..." />
    <ErrorBanner v-else-if="error" :message="error" @dismiss="error = ''" />

    <div v-else class="max-w-4xl mx-auto">
      <!-- Upload zone -->
      <label
        class="block w-full mb-6 rounded-lg border-2 border-dashed border-gray-300 bg-white py-8 text-center cursor-pointer hover:bg-gray-50 transition-colors"
      >
        <div class="i-carbon-upload text-2xl text-gray-400 mx-auto mb-2"></div>
        <div class="text-sm text-gray-600">
          {{ uploading ? 'Uploading...' : 'Click or drag to upload' }}
        </div>
        <input type="file" multiple class="hidden" :disabled="uploading" @change="handleUpload" />
      </label>

      <!-- Recent grid -->
      <section v-if="recent.length">
        <h2 class="text-xs font-semibold text-gray-400 uppercase tracking-wider mb-3">Recent uploads</h2>
        <div class="grid grid-cols-2 md:grid-cols-4 lg:grid-cols-6 gap-3">
          <div
            v-for="item in recent"
            :key="item.name"
            class="aspect-square bg-white rounded-lg border border-gray-200 overflow-hidden group cursor-pointer hover:border-admin-accent transition-colors relative"
            :title="'Click to copy URL: ' + item.name"
            @click="copyUrl(item)"
          >
            <img
              :src="item.url"
              :alt="item.name"
              class="w-full h-full object-cover"
              loading="lazy"
            />
            <div class="absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/60 to-transparent p-2 opacity-0 group-hover:opacity-100 transition-opacity">
              <div class="text-[10px] text-white truncate font-mono">{{ item.name }}</div>
            </div>
          </div>
        </div>
      </section>

      <EmptyState v-else icon="i-carbon-image">
        No uploads yet. Drop files above to get started.
      </EmptyState>
    </div>
  </div>
</template>
