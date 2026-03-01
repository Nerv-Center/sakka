<script setup lang="ts">
import type { VersionEntry } from '../../api/types'
import { useLocale } from '../../composables/useLocale'

defineProps<{
  entries: VersionEntry[]
  loading: boolean
  activeVersionId: string | null
  diffLoading: boolean
}>()

const emit = defineEmits<{
  'enter-diff': [entry: VersionEntry]
}>()

const { formatRelative } = useLocale()

function commitLabel(message: string): string {
  if (!message) return 'Untitled change'
  const colon = message.indexOf(':')
  return colon > 0 ? message.slice(0, colon).trim() : message
}

function commitTags(message: string): string[] {
  if (!message) return []
  const colon = message.indexOf(':')
  if (colon < 0) return []
  return message.slice(colon + 1).split(',').map(s => s.trim()).filter(Boolean)
}

function tagStyle(tag: string): string {
  switch (tag) {
    case 'title': return 'bg-blue-100 text-blue-600'
    case 'body': return 'bg-purple-100 text-purple-600'
    case 'tags': return 'bg-teal-100 text-teal-600'
    case 'summary': return 'bg-gray-200 text-gray-600'
    case 'publish': return 'bg-emerald-100 text-emerald-600'
    case 'unpublish': return 'bg-amber-100 text-amber-600'
    default: return 'bg-gray-100 text-gray-500'
  }
}
</script>

<template>
  <div class="w-80 border-l border-gray-200 bg-white flex flex-col shrink-0">
    <div class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 shrink-0">
      Version History
    </div>

    <div v-if="loading" class="flex-1 flex items-center justify-center">
      <span class="text-xs text-gray-400">Loading...</span>
    </div>

    <div v-else-if="entries.length === 0" class="flex-1 flex items-center justify-center p-4">
      <span class="text-xs text-gray-400 text-center">No versions yet. Save some changes first.</span>
    </div>

    <div v-else class="flex-1 overflow-y-auto">
      <button
        v-for="entry in entries"
        :key="entry.full_id"
        class="w-full text-left px-3 py-2 hover:bg-gray-50 cursor-pointer bg-transparent border-none border-b border-gray-100 transition-colors"
        :class="activeVersionId === entry.full_id
          ? 'bg-indigo-50 border-l-2 border-l-indigo-400'
          : 'border-l-2 border-l-transparent'"
        @click="emit('enter-diff', entry)"
      >
        <div class="flex items-center gap-1.5">
          <div v-if="diffLoading && activeVersionId === entry.full_id" class="i-carbon-renew text-xs text-indigo-500 animate-spin shrink-0"></div>
          <div class="text-xs text-gray-700 truncate">{{ commitLabel(entry.message) }}</div>
        </div>
        <div class="flex items-center gap-1 mt-0.5 flex-wrap">
          <span class="text-[10px] text-gray-400">{{ formatRelative(entry.timestamp) }}</span>
          <span class="text-[10px] text-gray-300 font-mono">{{ entry.id }}</span>
          <span
            v-for="tag in commitTags(entry.message)"
            :key="tag"
            class="px-1 py-0 rounded text-[9px] font-medium"
            :class="tagStyle(tag)"
          >{{ tag }}</span>
        </div>
        <div v-if="entry.note" class="text-[10px] text-gray-500 mt-0.5 italic truncate">{{ entry.note }}</div>
      </button>
    </div>
  </div>
</template>
