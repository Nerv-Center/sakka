<script setup lang="ts">
import { onMounted, onUnmounted } from 'vue'

const props = withDefaults(defineProps<{
  title: string
  width?: string
  maxHeight?: string
}>(), {
  width: '400px',
})

const emit = defineEmits<{
  close: []
}>()

function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape') emit('close')
}

onMounted(() => document.addEventListener('keydown', handleKeydown))
onUnmounted(() => document.removeEventListener('keydown', handleKeydown))
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-[9998] flex items-center justify-center">
      <!-- Backdrop -->
      <div class="absolute inset-0 bg-black/40" @mousedown="emit('close')"></div>

      <!-- Modal -->
      <div
        class="relative bg-white rounded-lg shadow-xl flex flex-col"
        :style="{ width, maxHeight }"
      >
        <!-- Header -->
        <div class="px-5 py-4 border-b border-gray-200 flex items-center gap-3 shrink-0">
          <h2 class="text-sm font-semibold text-gray-900">{{ title }}</h2>
          <div class="flex-1"></div>
          <slot name="header-actions" />
          <button
            class="text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-1"
            @click="emit('close')"
          >
            <div class="i-carbon-close text-lg"></div>
          </button>
        </div>

        <!-- Body -->
        <slot />

        <!-- Footer (standard button bar, only rendered when slot provided) -->
        <div v-if="$slots.footer" class="px-5 py-3 border-t border-gray-100 flex justify-end gap-2 shrink-0">
          <slot name="footer" />
        </div>
      </div>
    </div>
  </Teleport>
</template>
