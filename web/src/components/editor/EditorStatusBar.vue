<script setup lang="ts">
import { ref, watch, onMounted, onBeforeUnmount } from 'vue'
import type { CursorPosition } from '@/composables/useCodemirror'

const props = defineProps<{
  saveStatus: 'idle' | 'saved'
  isDirty: boolean
  cursor: CursorPosition
  lastSavedAt: number | null
}>()

// Relative time display that ticks every 30s
const savedAgo = ref('')
let tickTimer: ReturnType<typeof setInterval> | null = null

function updateSavedAgo() {
  if (!props.lastSavedAt) { savedAgo.value = ''; return }
  const seconds = Math.floor((Date.now() - props.lastSavedAt) / 1000)
  if (seconds < 10) savedAgo.value = 'just now'
  else if (seconds < 60) savedAgo.value = `${seconds}s ago`
  else if (seconds < 3600) savedAgo.value = `${Math.floor(seconds / 60)}m ago`
  else savedAgo.value = `${Math.floor(seconds / 3600)}h ago`
}

watch(() => props.lastSavedAt, updateSavedAgo, { immediate: true })

onMounted(() => {
  tickTimer = setInterval(updateSavedAgo, 30_000)
})
onBeforeUnmount(() => {
  if (tickTimer) clearInterval(tickTimer)
})
</script>

<template>
  <div class="flex items-center gap-2.5 px-3 py-0.5 bg-[#1e1e2e] border-t border-[#313244] text-[11px] text-[#585b70] shrink-0 select-none">
    <!-- Save status -->
    <span v-if="saveStatus === 'saved' && !isDirty" class="flex items-center gap-1">
      <span class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
      <span class="text-[#a6e3a1]">Saved{{ savedAgo ? ' ' + savedAgo : '' }}</span>
    </span>
    <span v-else-if="isDirty" class="flex items-center gap-1">
      <span class="inline-block w-1.5 h-1.5 rounded-full bg-amber-400"></span>
      <span class="text-[#f9e2af]">Unsaved</span>
    </span>

    <div class="flex-1"></div>

    <!-- Cursor position -->
    <span>
      Ln {{ cursor.line }}, Col {{ cursor.col }}<template v-if="cursor.selected"> ({{ cursor.selected }} selected)</template>
    </span>
    <span class="text-[#45475a]">|</span>
    <span>Typst</span>
  </div>
</template>
