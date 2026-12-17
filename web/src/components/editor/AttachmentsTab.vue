<script setup lang="ts">
import { ref, onBeforeUnmount } from 'vue'
import { useI18n } from 'vue-i18n'
import MediaBrowser from './MediaBrowser.vue'
import type { MediaEntry } from '@/api/types'
import type { LibraryDetails } from '@/composables/useLibraryAlt'

defineProps<{
  body: string
  space: string
  mediaItems: MediaEntry[]
  loading: boolean
}>()

const emit = defineEmits<{
  'insert-at-cursor': [url: string, details: LibraryDetails | null]
  'media-changed': []
  'find-in-post': [media: MediaEntry]
}>()

const { t } = useI18n()
const toastMessage = ref('')
let toastTimer: ReturnType<typeof setTimeout> | null = null

function handleSelect(url: string, details: LibraryDetails | null) {
  emit('insert-at-cursor', url, details)
  toastMessage.value = t('editor.attachmentsTab.inserted', { url })
  if (toastTimer) clearTimeout(toastTimer)
  toastTimer = setTimeout(() => { toastMessage.value = '' }, 2500)
}

onBeforeUnmount(() => { if (toastTimer) clearTimeout(toastTimer) })
</script>

<template>
  <div class="attachments-tab bg-admin-bg">
    <MediaBrowser
      :media-items="mediaItems"
      :loading="loading"
      :body="body"
      :space="space"
      class="flex-1"
      @select="handleSelect"
      @find="emit('find-in-post', $event)"
      @media-changed="emit('media-changed')"
    />
    <Transition name="toast">
      <div v-if="toastMessage" class="toast" role="status">{{ toastMessage }}</div>
    </Transition>
  </div>
</template>

<style scoped>
.attachments-tab { flex: 1; display: flex; flex-direction: column; min-height: 0; position: relative; }
.toast {
  position: absolute;
  bottom: 18px;
  left: 50%;
  transform: translateX(-50%);
  background: var(--admin-fg);
  color: var(--admin-bg);
  padding: 8px 16px;
  border-radius: 6px;
  font-size: 12px;
  box-shadow: 0 8px 24px rgba(0,0,0,0.15);
}
.toast-enter-active, .toast-leave-active { transition: opacity 0.2s, transform 0.2s; }
.toast-enter-from, .toast-leave-to { opacity: 0; transform: translate(-50%, 6px); }
</style>
