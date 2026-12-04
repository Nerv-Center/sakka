<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useEditorState } from '@/composables/useEditorState'
import { useLocale } from '@/composables/useLocale'
import { useUiDates } from '@/composables/useUiDates'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import DateInput from '@/components/ui/DateInput.vue'
import PublicationDateInput from '@/components/ui/PublicationDateInput.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'

const props = defineProps<{ zone: 'header' | 'panel' }>()

const { byline, versionNote, date, isEditing, publishAt, visibility, sticky, postStatus } = useEditorState()
const { t: tLocale } = useLocale()
const { date: formatDate, dateTime } = useUiDates()
const { t } = useI18n()

const visibilityOptions = computed(() => [
  { label: t('editor.publishingBlock.visibilityPublic'), value: 'public' },
  { label: t('editor.publishingBlock.visibilityUnlisted'), value: 'unlisted' },
  { label: t('editor.publishingBlock.visibilityPrivate'), value: 'private' },
])

const statusLabel = computed(() => {
  switch (postStatus.value) {
    case 'draft': return t('editor.publishingBlock.statusDraft')
    case 'scheduled': return t('editor.publishingBlock.statusScheduled')
    case 'published': return t('editor.publishingBlock.statusPublished')
    // Unknown status (future variant): read as draft rather than crash.
    default: return t('editor.publishingBlock.statusDraft')
  }
})

const statusColor = computed(() => {
  switch (postStatus.value) {
    case 'draft': return { dot: 'bg-gray-400', badge: 'border-admin-border text-admin-muted bg-admin-surface' } // theme-token-allow: status-dot palette
    case 'scheduled': return { dot: 'bg-amber-400', badge: 'border-amber-300 text-amber-600 bg-amber-50' }
    case 'published': return { dot: 'bg-emerald-500', badge: 'border-emerald-400 text-emerald-600 bg-emerald-50' }
    // Unknown status (future variant): read as draft rather than crash.
    default: return { dot: 'bg-gray-400', badge: 'border-admin-border text-admin-muted bg-admin-surface' } // theme-token-allow: status-dot palette
  }
})

// Convert UTC RFC3339 to local datetime-local input value
const localPublishAt = computed({
  get() {
    if (!publishAt.value) return ''
    const d = new Date(publishAt.value)
    if (isNaN(d.getTime())) return ''
    // Format as YYYY-MM-DDTHH:MM for datetime-local input
    const pad = (n: number) => n.toString().padStart(2, '0')
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`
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
      <span
        class="text-xs px-2.5 py-1 rounded-full border flex items-center gap-1.5"
        :class="statusColor.badge"
      >
        <span class="inline-block w-1.5 h-1.5 rounded-full" :class="statusColor.dot"></span>
        {{ statusLabel }}
      </span>

      <input
        v-if="isEditing"
        type="text"
        v-model="versionNote"
        :placeholder="t('editor.publishingBlock.versionNoteOptional')"
        class="text-xs px-2 py-1 rounded-md border border-admin-border bg-admin-surface text-admin-fg w-48 outline-none focus:border-admin-accent placeholder:text-admin-muted"
      />

      <span v-if="date" class="text-xs text-admin-muted">{{ tLocale('created') }} {{ formatDate(date) }}</span>

      <span
        v-if="postStatus === 'scheduled' && publishAt"
        class="text-xs text-amber-500 flex items-center gap-1"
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
        <span
          class="text-sm px-3 py-1.5 rounded-md border flex items-center gap-2 w-full"
          :class="statusColor.badge"
        >
          <span class="inline-block w-2 h-2 rounded-full" :class="statusColor.dot"></span>
          {{ statusLabel }}
        </span>
      </div>

      <!-- Publish date (editable) -->
      <PublicationDateInput v-model="date" />

      <div>
        <label for="post-byline" class="text-xs font-medium text-admin-muted mb-1.5 block">{{ t('editor.publishingBlock.byline') }}</label>
        <input id="post-byline" v-model="byline" type="text" maxlength="200"
          class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg outline-none focus:border-admin-accent" />
      </div>

      <!-- Schedule datetime -->
      <div>
        <label class="text-xs font-medium text-admin-muted mb-1.5 block">{{ t('editor.publishingBlock.schedule') }}</label>
        <DateInput v-model="localPublishAt" time class="w-full" />
        <button
          v-if="publishAt"
          class="mt-1 text-xs text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer p-0"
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
          :placeholder="t('editor.publishingBlock.visibilityPlaceholder')"
          @update:model-value="visibility = $event as string"
        />
      </div>

      <!-- Sticky toggle -->
      <div class="flex items-center justify-between">
        <label class="text-xs font-medium text-admin-muted">{{ t('editor.publishingBlock.sticky') }}</label>
        <ToggleSwitch v-model="sticky" />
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
