<script setup lang="ts">
import type { VersionEntry } from '@/api/types'
import { useUiDates } from '@/composables/useUiDates'
import { useI18n } from 'vue-i18n'

defineProps<{
  entries: VersionEntry[]
  loading: boolean
  activeVersionId: string | null
  diffLoading: boolean
}>()

const emit = defineEmits<{
  'enter-diff': [entry: VersionEntry]
}>()

const { relative: formatRelative } = useUiDates()
const { t } = useI18n()

function commitLabel(message: string): string {
  if (!message) return t('editor.historyPanel.untitledChange')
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
    case 'title': return 'bg-blue-100 text-blue-600' // theme-token-allow: change-type palette
    case 'body': return 'bg-purple-100 text-purple-600'
    case 'tags': return 'bg-teal-100 text-teal-600'
    case 'summary': return 'bg-gray-200 text-admin-muted' // theme-token-allow: change-type palette
    case 'publish': return 'bg-emerald-100 text-emerald-600'
    case 'unpublish': return 'bg-amber-100 text-amber-600'
    default: return 'bg-admin-surface text-admin-muted'
  }
}
</script>

<template>
  <div class="bg-admin-surface flex flex-col overflow-hidden">
    <div class="px-3 py-1.5 border-b border-admin-border text-xs text-admin-muted shrink-0">
      {{ t('editor.historyPanel.title') }}
    </div>

    <div v-if="loading" class="flex-1 flex items-center justify-center">
      <span class="text-xs text-admin-muted">{{ t('editor.historyPanel.loading') }}</span>
    </div>

    <div v-else-if="entries.length === 0" class="flex-1 flex items-center justify-center p-4">
      <span class="text-xs text-admin-muted text-center">{{ t('editor.historyPanel.empty') }}</span>
    </div>

    <div v-else class="flex-1 overflow-y-auto">
      <button
        v-for="entry in entries"
        :key="entry.full_id"
        class="w-full text-left px-3 py-2 hover:bg-admin-accent-soft cursor-pointer bg-transparent border-none border-b border-admin-border transition-colors"
        :class="activeVersionId === entry.full_id
          ? 'bg-admin-accent-soft border-l-2 border-l-admin-accent'
          : 'border-l-2 border-l-transparent'"
        @click="emit('enter-diff', entry)"
      >
        <div class="flex items-center gap-1.5">
          <div v-if="diffLoading && activeVersionId === entry.full_id" class="i-carbon-renew text-xs text-admin-accent animate-spin shrink-0"></div>
          <div class="text-xs text-admin-fg truncate">{{ commitLabel(entry.message) }}</div>
        </div>
        <div class="flex items-center gap-1 mt-0.5 flex-wrap">
          <span class="text-[10px] text-admin-muted">{{ formatRelative(entry.timestamp) }}</span>
          <span class="text-[10px] text-admin-muted font-mono">{{ entry.id }}</span>
          <span
            v-for="tag in commitTags(entry.message)"
            :key="tag"
            class="px-1 py-0 rounded text-[9px] font-medium"
            :class="tagStyle(tag)"
          >{{ tag }}</span>
        </div>
        <div v-if="entry.note" class="text-[10px] text-admin-muted mt-0.5 italic truncate">{{ entry.note }}</div>
      </button>
    </div>
  </div>
</template>
