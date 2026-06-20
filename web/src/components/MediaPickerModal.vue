<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { listMedia } from '@/api/client'
import type { MediaEntry } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import BaseModal from './ui/BaseModal.vue'
import MediaBrowser from './editor/MediaBrowser.vue'

const emit = defineEmits<{
  select: [url: string]
  close: []
}>()
const { t } = useI18n()

const files = ref<MediaEntry[]>([])
const loading = ref(true)
const error = ref('')

onMounted(async () => {
  try {
    files.value = await listMedia()
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to load media')
  } finally {
    loading.value = false
  }
})

function onMediaChanged() {
  listMedia().then(m => { files.value = m }).catch((e) => { console.warn('Failed to refresh media list:', e) })
}
</script>

<template>
  <BaseModal :title="t('components.mediaPickerModal.title')" width="640px" max-height="80vh" @close="emit('close')">
    <div v-if="error" class="px-5 py-2 bg-red-50 text-red-700 text-xs border-b border-red-200">
      {{ error }}
    </div>
    <div class="flex-1 overflow-y-auto">
      <MediaBrowser
        :media-items="files"
        :loading="loading"
        title="Images"
        @select="emit('select', $event)"
        @media-changed="onMediaChanged"
      />
    </div>
  </BaseModal>
</template>
