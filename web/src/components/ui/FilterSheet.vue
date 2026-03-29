<script setup lang="ts">
import { ref } from 'vue'

defineProps<{
  activeCount?: number
}>()

const open = ref(false)

function toggle() { open.value = !open.value }
function close() { open.value = false }

defineExpose({ close })
</script>

<template>
  <button
    class="select-trigger text-xs px-2 py-1 gap-1 h-7.5"
    @click="toggle"
  >
    <div class="i-carbon-filter text-xs" :class="activeCount ? 'text-indigo-500' : 'text-gray-400'" />
    <span>Filter</span>
    <span
      v-if="activeCount"
      class="w-1.5 h-1.5 rounded-full bg-indigo-500"
    />
  </button>

  <Teleport to="body">
    <Transition name="fs">
      <div v-if="open" class="fixed inset-0 z-50">
        <div class="absolute inset-0 bg-black/30" @click="close" />

        <div class="absolute bottom-0 left-0 right-0 bg-white rounded-t-2xl max-h-[80vh] overflow-y-auto z-10 shadow-xl">
          <div class="flex justify-center pt-3 pb-1">
            <div class="w-8 h-1 rounded-full bg-gray-300" />
          </div>

          <div class="px-4 pb-3 flex items-center justify-between">
            <span class="text-sm font-semibold text-gray-900">Filters</span>
            <button
              class="text-xs font-medium text-indigo-500 bg-transparent border-none cursor-pointer"
              @click="close"
            >Done</button>
          </div>

          <div class="px-4 pb-6 flex flex-col gap-3 filter-sheet-body">
            <slot />
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.fs-enter-active { transition: opacity 0.2s ease-out; }
.fs-enter-active > :last-child { transition: transform 0.25s ease-out; }
.fs-leave-active { transition: opacity 0.15s ease-in; }
.fs-leave-active > :last-child { transition: transform 0.2s ease-in; }
.fs-enter-from { opacity: 0; }
.fs-enter-from > :last-child { transform: translateY(100%); }
.fs-leave-to { opacity: 0; }
.fs-leave-to > :last-child { transform: translateY(100%); }

/* Stretch filter components to full width inside the sheet */
.filter-sheet-body > :deep(*) { width: 100%; display: flex; }
.filter-sheet-body > :deep(*) > .select-trigger { width: 100%; }
</style>
