<script setup lang="ts">
import type { CursorPosition } from '@/composables/useCodemirror'

defineProps<{
  saveStatus: 'idle' | 'saved'
  isDirty: boolean
  cursor: CursorPosition
}>()
</script>

<template>
  <div class="flex items-center gap-2.5 px-3 py-0.5 bg-[#1e1e2e] border-t border-[#313244] text-[11px] text-[#585b70] shrink-0 select-none">
    <!-- Save status -->
    <span v-if="saveStatus === 'saved' && !isDirty" class="flex items-center gap-1">
      <span class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
      <span class="text-[#a6e3a1]">Saved</span>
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
