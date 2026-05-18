<script setup lang="ts">
defineProps<{
  title: string
  size?: 'md' | 'lg'
}>()

const emit = defineEmits<{
  close: []
}>()

function onOverlayClick(e: MouseEvent) {
  if (e.target === e.currentTarget) emit('close')
}

function onKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape') emit('close')
}
</script>

<template>
  <Teleport to="body">
    <div
      class="fixed inset-0 z-100 flex items-start justify-center pt-20 bg-black/15"
      @click="onOverlayClick"
      @keydown="onKeydown"
    >
      <div class="bg-white rounded-xl shadow-xl w-full max-h-[85vh] flex flex-col overflow-hidden" :class="size === 'lg' ? 'max-w-lg' : 'max-w-md'" @click.stop>
        <div class="flex items-center px-4 py-3 border-b border-gray-100 shrink-0">
          <span class="text-sm font-semibold text-gray-800">{{ title }}</span>
          <div class="flex-1"></div>
          <button
            class="w-6 h-6 flex items-center justify-center rounded text-gray-400 hover:text-gray-600 hover:bg-gray-100 bg-transparent border-none cursor-pointer transition-colors"
            @click="emit('close')"
          >
            <div class="i-carbon-close text-sm"></div>
          </button>
        </div>
        <div class="px-4 py-4 overflow-y-auto">
          <slot />
        </div>
      </div>
    </div>
  </Teleport>
</template>
