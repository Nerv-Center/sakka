<!-- Floating action bar shown while media files are selected. -->
<script setup lang="ts">
defineProps<{
  bulkMode: boolean
  bulkSelected: Set<string>
  bulkDownloading: boolean
}>()

const confirmBulkDelete = defineModel<boolean>('confirmBulkDelete', { required: true })

const emit = defineEmits<{
  selectAllVisible: []
  deselectAll: []
  encode: []
  download: []
}>()
</script>

<template>
  <!-- Bulk action bar -->
  <Transition name="slide-up">
    <div
      v-if="bulkMode"
      class="fixed bottom-6 left-1/2 -translate-x-1/2 z-50 bg-admin-rail-bg text-white rounded-lg shadow-xl px-5 py-3 flex items-center gap-4 [--admin-focus-ring:var(--admin-rail-fg)]"
    >
      <span class="text-sm font-medium">
        {{ bulkSelected.size }} file{{ bulkSelected.size === 1 ? '' : 's' }} selected
      </span>
      <button
        class="text-xs text-admin-muted hover:text-white cursor-pointer bg-transparent border-0 underline"
        @click="emit('selectAllVisible')"
      >
        Select all visible
      </button>
      <button
        class="text-xs text-admin-muted hover:text-white cursor-pointer bg-transparent border-0 underline"
        @click="emit('deselectAll')"
      >
        Deselect all
      </button>
      <div class="w-px h-5 bg-white/20"></div>
      <button
        data-testid="encode-selected-media"
        class="px-3 py-1.5 text-sm font-medium rounded-md bg-admin-accent hover:opacity-90 text-admin-accent-fg border-0 cursor-pointer transition-opacity"
        @click="emit('encode')"
      >
        Encode
      </button>
      <button
        class="px-3 py-1.5 text-sm font-medium rounded-md bg-admin-accent hover:opacity-90 text-admin-accent-fg border-0 cursor-pointer transition-opacity"
        :disabled="bulkDownloading"
        @click="emit('download')"
      >
        {{ bulkDownloading ? 'Downloading...' : 'Download ZIP' }}
      </button>
      <button
        class="px-3 py-1.5 text-sm font-medium rounded-md bg-red-600 hover:bg-red-700 text-white border-0 cursor-pointer transition-colors"
        @click="confirmBulkDelete = true"
      >
        Delete {{ bulkSelected.size }}
      </button>
    </div>
  </Transition>
</template>

<style scoped>
.slide-up-enter-active,
.slide-up-leave-active {
  transition: all 0.2s ease;
}
.slide-up-enter-from,
.slide-up-leave-to {
  opacity: 0;
  transform: translateX(-50%) translateY(16px);
}
</style>
