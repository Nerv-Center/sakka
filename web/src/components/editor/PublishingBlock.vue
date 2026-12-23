<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useEditorState } from '@/composables/useEditorState'
import { useLocale } from '@/composables/useLocale'
import { useScheduleBlockedLabel } from '@/composables/useScheduleBlockedLabel'
import { useUiDates } from '@/composables/useUiDates'
import Badge from '@/components/ui/Badge.vue'
import { statusVariant } from '@/utils/post-status'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import DateInput from '@/components/ui/DateInput.vue'
import PublicationDateInput from '@/components/ui/PublicationDateInput.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'

const props = defineProps<{ zone: 'header' | 'panel' }>()

const { byline, versionNote, date, isEditing, publishAt, blockedTime, visibility, sticky, postStatus, scheduleBlocked, limitedEditing } = useEditorState()
const scheduleBlockedLabel = useScheduleBlockedLabel()
const { t: tLocale } = useLocale()
const { date: formatDate, dateTime } = useUiDates()
const { t } = useI18n()

const visibilityOptions = computed(() => [
  { label: t('editor.publishingBlock.visibilityPublic'), value: 'public' },
  { label: t('editor.publishingBlock.visibilityUnlisted'), value: 'unlisted' },
  { label: t('editor.publishingBlock.visibilityPrivate'), value: 'private' },
])

const statusLabel = computed(() => {
  if (scheduleBlocked.value) return scheduleBlockedLabel(blockedTime.value)
  switch (postStatus.value) {
    case 'draft': return t('editor.publishingBlock.statusDraft')
    case 'scheduled': return t('editor.publishingBlock.statusScheduled')
    case 'published': return t('editor.publishingBlock.statusPublished')
    case 'invalidPublishAt': return t('content.postTable.statusInvalidPublishAt')
    // Unknown status (future variant): read as draft rather than crash.
    default: return t('editor.publishingBlock.statusDraft')
  }
})

// Unknown status (future variant) reads as draft, like the label above.
const statusBadgeVariant = computed(() => {
  if (scheduleBlocked.value) return statusVariant('scheduleBlocked')
  return statusVariant(['scheduled', 'published', 'invalidPublishAt'].includes(postStatus.value) ? postStatus.value : 'draft')
})

// Convert UTC RFC3339 to local datetime-local input value
const localPublishAt = computed({
  get() {
    if (!publishAt.value) return ''
    const d = new Date(publishAt.value)
    if (isNaN(d.getTime())) return ''
    // Format as YYYY-MM-DDTHH:MM for datetime-local input
    const pad = (n: number, digits = 2) => n.toString().padStart(digits, '0')
    return `${pad(d.getFullYear(), 4)}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`
  },
  set(val: string) {
    if (!val) {
      publishAt.value = null
      return
    }
    // Convert local datetime-local to UTC RFC3339
    const d = new Date(val)
    if (!isNaN(d.getTime())) {
      publishAt.value = d.toISOString()
    }
  },
})
</script>

<template>
  <!-- Header mode: compact inline row -->
  <template v-if="props.zone === 'header'">
    <div class="flex items-center gap-3">
      <!-- Read-only status badge -->
      <Badge dot :variant="statusBadgeVariant">{{ statusLabel }}</Badge>

      <input
        v-if="isEditing"
        type="text"
        v-model="versionNote"
        :placeholder="t('editor.publishingBlock.versionNoteOptional')"
        class="text-xs px-2 py-1 rounded-md border border-admin-border bg-admin-surface text-admin-fg w-48 outline-none focus:border-admin-accent placeholder:text-admin-muted"
      />

      <span v-if="date" class="text-xs text-admin-muted">{{ tLocale('created') }} {{ formatDate(date) }}</span>

      <span
        v-if="postStatus === 'scheduled' && publishAt && !scheduleBlocked"
        class="text-xs text-admin-warning-text flex items-center gap-1"
      >
        <div class="i-carbon-time text-sm"></div>
        {{ dateTime(publishAt) }}
      </span>
    </div>
  </template>

  <!-- Panel mode: labeled section -->
  <template v-else>
    <div class="p-3 space-y-3">
      <!-- Status (read-only badge) -->
      <div>
        <label class="text-xs font-medium text-admin-muted mb-1.5 block">{{ t('editor.publishingBlock.status') }}</label>
        <Badge dot :variant="statusBadgeVariant">{{ statusLabel }}</Badge>
      </div>

      <!-- Publish date (editable) -->
      <PublicationDateInput v-model="date" :disabled="limitedEditing" />

      <div>
        <label for="post-byline" class="text-xs font-medium text-admin-muted mb-1.5 block">{{ t('editor.publishingBlock.byline') }}</label>
        <input id="post-byline" v-model="byline" type="text" maxlength="200" :disabled="limitedEditing"
          class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg outline-none focus:border-admin-accent disabled:bg-admin-bg disabled:text-admin-muted" />
      </div>

      <!-- Schedule datetime -->
      <div>
        <label class="text-xs font-medium text-admin-muted mb-1.5 block">{{ t('editor.publishingBlock.schedule') }}</label>
        <DateInput v-model="localPublishAt" time class="w-full" />
        <button
          v-if="publishAt"
          class="mt-1 text-xs text-admin-muted enabled:hover:text-admin-fg bg-transparent border-none cursor-pointer p-0 disabled:opacity-50 disabled:cursor-default"
          :disabled="limitedEditing"
          @click="publishAt = null"
        >
          {{ t('editor.publishingBlock.clearSchedule') }}
        </button>
      </div>

      <!-- Visibility -->
      <div>
        <label class="text-xs font-medium text-admin-muted mb-1.5 block">{{ t('editor.publishingBlock.visibility') }}</label>
        <SearchSelect
          :model-value="visibility"
          :options="visibilityOptions"
          label-key="label"
          value-key="value"
          :clearable="false"
          :disabled="limitedEditing"
          :placeholder="t('editor.publishingBlock.visibilityPlaceholder')"
          @update:model-value="visibility = $event as string"
        />
      </div>

      <!-- Sticky toggle -->
      <div class="flex items-center justify-between">
        <label class="text-xs font-medium text-admin-muted">{{ t('editor.publishingBlock.sticky') }}</label>
        <ToggleSwitch v-model="sticky" :disabled="limitedEditing" />
      </div>

      <!-- Version note -->
      <div v-if="isEditing">
        <label class="text-xs font-medium text-admin-muted mb-1.5 block">{{ t('editor.publishingBlock.versionNote') }}</label>
        <input
          type="text"
          v-model="versionNote"
          :placeholder="t('editor.publishingBlock.versionNotePlaceholder')"
          class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg outline-none focus:border-admin-accent placeholder:text-admin-muted"
        />
      </div>
    </div>
  </template>
</template>
