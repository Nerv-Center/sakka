<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { listMedia } from '@/api/media'
import type { MediaEntry } from '@/api/types'
import { toErrorMessage } from '@/utils/error'
import BaseModal from './ui/BaseModal.vue'
import MediaBrowser from './editor/MediaBrowser.vue'
import { fileExtension } from '@/utils/mediaTypes'
import type { LibraryDetails } from '@/composables/useLibraryAlt'

const props = defineProps<{
  extensions?: string[]
  title?: string
  /** Space an upload is stored in. Without one, the file is shared. */
  uploadSpace?: string
}>()

const emit = defineEmits<{
  /** The chosen file, with the library's alt text and caption at that moment, or `null` when they could not be read */
  select: [url: string, details: LibraryDetails | null]
  close: []
}>()
const { t } = useI18n()

const files = ref<MediaEntry[]>([])
const loading = ref(true)
const error = ref('')
const accepted = (name: string) => !props.extensions || props.extensions.includes(fileExtension(name))
const matchingFiles = computed(() => files.value.filter(file => accepted(file.name)))
function select(url: string, details: LibraryDetails | null) {
  if (accepted(url)) emit('select', url, details)
}

onMounted(async () => {
  try {
    files.value = await listMedia()
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not load media. Reload the page to try again.')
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
    <div v-if="error" class="px-5 py-2 bg-admin-danger-soft text-admin-danger-text text-xs border-b border-admin-danger-border">
      {{ error }}
    </div>
    <div class="flex-1 overflow-y-auto">
      <MediaBrowser
        :media-items="matchingFiles"
        :loading="loading"
        :title="title"
        :upload-space="uploadSpace"
        @select="select"
        @media-changed="onMediaChanged"
      />
    </div>
  </BaseModal>
</template>
