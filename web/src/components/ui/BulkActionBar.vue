<script setup lang="ts">
import { useI18n } from 'vue-i18n'

defineProps<{ count: number }>()
const emit = defineEmits<{ clear: [] }>()
const { t } = useI18n()
</script>

<template>
  <Teleport to="body">
    <div class="fixed bottom-6 left-1/2 -translate-x-1/2 z-50 flex items-center gap-3 px-4 py-2.5 bg-admin-rail-bg text-white rounded-xl shadow-lg shadow-black/30 [--admin-focus-ring:var(--admin-rail-fg)]">
      <span class="text-sm font-medium">{{ t('ui.bulkActionBar.selected', { count }) }}</span>
      <div class="w-px h-4 bg-white/15" />
      <slot />
      <div class="w-px h-4 bg-white/15" />
      <button
        class="px-2.5 py-1 text-xs rounded-md text-admin-muted hover:text-white cursor-pointer transition-colors bg-transparent border-none"
        @click="emit('clear')"
      >
        {{ t('ui.bulkActionBar.clear') }}
      </button>
    </div>
  </Teleport>
</template>
