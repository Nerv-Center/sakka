<script setup lang="ts">
import { onMounted, onUnmounted } from 'vue'

const props = defineProps<{
  title: string
  message: string
  confirmLabel?: string
  confirmClass?: string
  loading?: boolean
}>()

const emit = defineEmits<{
  confirm: []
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
      <div class="relative bg-white rounded-lg shadow-xl w-[400px] flex flex-col">
        <!-- Header -->
        <div class="px-5 py-4 border-b border-gray-200 flex items-center gap-3 shrink-0">
          <h2 class="text-sm font-semibold text-gray-900">{{ title }}</h2>
          <div class="flex-1"></div>
          <button
            class="text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-1"
            @click="emit('close')"
          >
            <div class="i-carbon-close text-lg"></div>
          </button>
        </div>

        <!-- Body -->
        <div class="px-5 py-4 text-sm text-gray-600">
          {{ message }}
        </div>

        <!-- Footer -->
        <div class="px-5 py-3 border-t border-gray-100 flex justify-end gap-2 shrink-0">
          <button
            class="px-3 py-1.5 text-sm rounded-md border border-gray-300 text-gray-600 bg-white hover:bg-gray-50 cursor-pointer transition-colors"
            :disabled="loading"
            @click="emit('close')"
          >
            Cancel
          </button>
          <button
            class="px-3 py-1.5 text-sm rounded-md text-white cursor-pointer transition-colors disabled:opacity-60"
            :class="confirmClass || 'bg-red-500 hover:bg-red-600'"
            :disabled="loading"
            @click="emit('confirm')"
          >
            {{ loading ? 'Deleting...' : (confirmLabel || 'Confirm') }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
