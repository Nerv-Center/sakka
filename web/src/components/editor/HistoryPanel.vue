<script setup lang="ts">
import type { VersionEntry } from '@/api/types'
import { useUiDates } from '@/composables/useUiDates'
import { useI18n } from 'vue-i18n'
import Badge from '@/components/ui/Badge.vue'
import EmptyState from '@/components/ui/EmptyState.vue'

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

/** Badge colour per change type; summary and unknown types are grey. */
const TAG_VARIANT: Record<string, string> = {
  title: 'blue',
  body: 'purple',
  tags: 'teal',
  publish: 'emerald',
  unpublish: 'amber',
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

    <EmptyState v-else-if="entries.length === 0" compact class="flex-1 justify-center">{{ t('editor.historyPanel.empty') }}</EmptyState>

    <div v-else class="flex-1 overflow-y-auto">
      <button
        v-for="entry in entries"
        :key="entry.full_id"
        class="w-full text-left px-3 py-2 hover:bg-admin-accent-soft cursor-pointer border-none border-b border-admin-border transition-colors"
        :class="activeVersionId === entry.full_id
          ? 'bg-admin-accent-soft border-l-2 border-l-admin-accent'
          : 'bg-transparent border-l-2 border-l-transparent'"
        @click="emit('enter-diff', entry)"
      >
        <div class="flex items-center gap-1.5">
          <div v-if="diffLoading && activeVersionId === entry.full_id" class="i-carbon-renew text-xs text-admin-accent animate-spin shrink-0"></div>
          <div class="text-xs text-admin-fg truncate">{{ commitLabel(entry.message) }}</div>
        </div>
        <div class="flex items-center gap-1 mt-0.5 flex-wrap">
          <span class="text-[10px] text-admin-muted">{{ formatRelative(entry.timestamp) }}</span>
          <span class="text-[10px] text-admin-muted font-mono">{{ entry.id }}</span>
          <Badge
            v-for="tag in commitTags(entry.message)"
            :key="tag"
            :variant="TAG_VARIANT[tag] ?? 'gray'"
            size="xs"
          >{{ tag }}</Badge>
        </div>
        <div v-if="entry.note" class="text-[10px] text-admin-muted mt-0.5 italic truncate">{{ entry.note }}</div>
      </button>
    </div>
  </div>
</template>
