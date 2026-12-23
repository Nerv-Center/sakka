<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { PostEntry, TagInfo } from '@/api/types'
import { useScheduleBlockedLabel } from '@/composables/useScheduleBlockedLabel'
import { useUiDates } from '@/composables/useUiDates'
import EmptyState from '@/components/ui/EmptyState.vue'
import Badge from '@/components/ui/Badge.vue'
import { postStatus, statusVariant } from '@/utils/post-status'
import { comparePublicationDates } from '@/utils/publication-date'

const { t } = useI18n()
const { date: formatDate } = useUiDates()
const scheduleBlockedLabel = useScheduleBlockedLabel()

const props = defineProps<{
  posts: PostEntry[]
  allTags: TagInfo[]
  quickEditSaving: boolean
}>()

const emit = defineEmits<{
  open: [post: PostEntry]
  move: [posts: PostEntry[]]
  delete: [posts: PostEntry[]]
}>()

// Notes: most recent first
const sorted = computed(() =>
  props.posts.slice().sort((a, b) => comparePublicationDates(b.date, a.date))
)
</script>

<template>
  <div class="bg-admin-surface rounded-lg border border-admin-border overflow-hidden">
    <EmptyState v-if="sorted.length === 0" compact>{{ t('content.notesList.empty') }}</EmptyState>
    <div v-else class="divide-y divide-admin-border">
      <div
        v-for="post in sorted"
        :key="`${post.space}/${post.category}/${post.slug}`"
        class="flex items-center gap-4 py-2.5 px-4 hover:bg-admin-accent-soft transition-colors group"
      >
        <time class="text-xs text-admin-muted tabular-nums shrink-0 w-24">{{ formatDate(post.date) }}</time>
        <button
          class="text-left flex-1 min-w-0 bg-transparent border-none cursor-pointer p-0"
          @click="emit('open', post)"
        >
          <div class="font-medium text-admin-fg hover:text-admin-accent transition-colors truncate">
            {{ post.title }}
          </div>
          <div v-if="post.summary" class="text-xs text-admin-muted truncate max-w-lg">
            {{ post.summary }}
          </div>
        </button>
        <Badge v-if="postStatus(post) === 'scheduleBlocked'" dot :variant="statusVariant('scheduleBlocked')" class="shrink-0">{{ scheduleBlockedLabel() }}</Badge>
        <Badge v-else-if="post.draft" dot variant="draft" class="shrink-0">{{ t('content.notesList.draft') }}</Badge>
        <div class="flex items-center gap-0.5 opacity-0 group-hover:opacity-100 transition-opacity shrink-0">
          <button
            class="text-admin-muted enabled:hover:text-admin-accent-text bg-transparent border-none cursor-pointer p-1 rounded enabled:hover:bg-admin-accent-soft transition-colors disabled:opacity-50 disabled:cursor-default"
            :disabled="post.limited_editing"
            :title="t('content.notesList.moveTitle')"
            @click.stop="emit('move', [post])"
          >
            <div class="i-carbon-move block text-sm"></div>
          </button>
          <button
            class="text-admin-muted enabled:hover:text-admin-danger-text bg-transparent border-none cursor-pointer p-1 rounded enabled:hover:bg-admin-danger-soft transition-colors disabled:opacity-50 disabled:cursor-default"
            :disabled="post.limited_editing"
            :title="t('content.notesList.trashTitle')"
            @click.stop="emit('delete', [post])"
          >
            <div class="i-carbon-trash-can block text-sm"></div>
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
