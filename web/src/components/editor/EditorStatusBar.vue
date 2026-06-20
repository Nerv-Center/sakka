<script setup lang="ts">
import { ref, watch, onMounted, onBeforeUnmount } from 'vue'
import { useI18n } from 'vue-i18n'
import type { CursorPosition } from '@/composables/useCodemirror'

const { t } = useI18n()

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
  if (seconds < 10) savedAgo.value = t('editor.editorStatusBar.justNow')
  else if (seconds < 60) savedAgo.value = t('editor.editorStatusBar.secondsAgo', { n: seconds })
  else if (seconds < 3600) savedAgo.value = t('editor.editorStatusBar.minutesAgo', { n: Math.floor(seconds / 60) })
  else savedAgo.value = t('editor.editorStatusBar.hoursAgo', { n: Math.floor(seconds / 3600) })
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
      <span class="text-[#a6e3a1]">{{ savedAgo ? t('editor.editorStatusBar.savedAgo', { ago: savedAgo }) : t('editor.editorStatusBar.saved') }}</span>
    </span>
    <span v-else-if="isDirty" class="flex items-center gap-1">
      <span class="inline-block w-1.5 h-1.5 rounded-full bg-amber-400"></span>
      <span class="text-[#f9e2af]">{{ t('editor.editorStatusBar.unsaved') }}</span>
    </span>

    <div class="flex-1"></div>

    <!-- Cursor position -->
    <span>
      {{ t('editor.editorStatusBar.cursor', { line: cursor.line, col: cursor.col }) }}<template v-if="cursor.selected"> {{ t('editor.editorStatusBar.selected', { count: cursor.selected }) }}</template>
    </span>
    <span class="text-[#45475a]">|</span>
    <span>{{ t('editor.editorStatusBar.language') }}</span>
  </div>
</template>
