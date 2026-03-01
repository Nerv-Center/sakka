<script setup lang="ts">
import { computed } from 'vue'
import { useEditorState } from '../../composables/useEditorState'
import { useLocale } from '../../composables/useLocale'

const props = defineProps<{ zone: 'header' | 'panel' }>()

const { draft, versionNote, date, isEditing, publishAt, visibility, sticky, postStatus } = useEditorState()
const { t, formatDate } = useLocale()

const statusLabel = computed(() => {
  switch (postStatus.value) {
    case 'draft': return 'Draft'
    case 'scheduled': return 'Scheduled'
    case 'published': return 'Published'
  }
})

const statusColor = computed(() => {
  switch (postStatus.value) {
    case 'draft': return { dot: 'bg-gray-400', badge: 'border-gray-300 text-gray-500 bg-gray-50' }
    case 'scheduled': return { dot: 'bg-amber-400', badge: 'border-amber-300 text-amber-600 bg-amber-50' }
    case 'published': return { dot: 'bg-emerald-500', badge: 'border-emerald-400 text-emerald-600 bg-emerald-50' }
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
        placeholder="Version note (optional)"
        class="text-xs px-2 py-1 rounded-md border border-gray-200 bg-white text-gray-600 w-48 outline-none focus:border-indigo-300 placeholder:text-gray-300"
      />

      <span v-if="date" class="text-xs text-gray-400">{{ t('created') }} {{ formatDate(date) }}</span>

      <span
        v-if="postStatus === 'scheduled' && publishAt"
        class="text-xs text-amber-500 flex items-center gap-1"
      >
        <div class="i-carbon-time text-sm"></div>
        {{ new Date(publishAt).toLocaleString() }}
      </span>
    </div>
  </template>

  <!-- Panel mode: labeled section -->
  <template v-else>
    <div class="p-3 space-y-3">
      <!-- Status (read-only badge) -->
      <div>
        <label class="text-xs font-medium text-gray-500 mb-1.5 block">Status</label>
        <span
          class="text-sm px-3 py-1.5 rounded-md border flex items-center gap-2 w-full"
          :class="statusColor.badge"
        >
          <span class="inline-block w-2 h-2 rounded-full" :class="statusColor.dot"></span>
          {{ statusLabel }}
        </span>
      </div>

      <!-- Publish date (editable) -->
      <div>
        <label class="text-xs font-medium text-gray-500 mb-1.5 block">{{ t('created') }}</label>
        <input
          type="date"
          v-model="date"
          class="w-full text-sm px-2.5 py-1.5 rounded-md border border-gray-200 bg-white text-gray-700 outline-none focus:border-indigo-300"
        />
      </div>

      <!-- Schedule datetime -->
      <div>
        <label class="text-xs font-medium text-gray-500 mb-1.5 block">Schedule</label>
        <input
          type="datetime-local"
          v-model="localPublishAt"
          class="w-full text-sm px-2.5 py-1.5 rounded-md border border-gray-200 bg-white text-gray-700 outline-none focus:border-indigo-300"
        />
        <button
          v-if="publishAt"
          class="mt-1 text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-0"
          @click="publishAt = null"
        >
          Clear schedule
        </button>
      </div>

      <!-- Visibility -->
      <div>
        <label class="text-xs font-medium text-gray-500 mb-1.5 block">Visibility</label>
        <select
          v-model="visibility"
          class="w-full text-sm px-2.5 py-1.5 rounded-md border border-gray-200 bg-white text-gray-700 outline-none focus:border-indigo-300"
        >
          <option value="public">Public</option>
          <option value="unlisted">Unlisted</option>
        </select>
      </div>

      <!-- Sticky toggle -->
      <div class="flex items-center justify-between">
        <label class="text-xs font-medium text-gray-500">Sticky (pin to top)</label>
        <button
          class="w-9 h-5 rounded-full transition-colors relative border-none cursor-pointer"
          :class="sticky ? 'bg-indigo-500' : 'bg-gray-300'"
          @click="sticky = !sticky"
        >
          <span
            class="absolute top-0.5 w-4 h-4 rounded-full bg-white shadow transition-transform"
            :class="sticky ? 'translate-x-4' : 'translate-x-0.5'"
          ></span>
        </button>
      </div>

      <!-- Version note -->
      <div v-if="isEditing">
        <label class="text-xs font-medium text-gray-500 mb-1.5 block">Version Note</label>
        <input
          type="text"
          v-model="versionNote"
          placeholder="Describe this change..."
          class="w-full text-sm px-2.5 py-1.5 rounded-md border border-gray-200 bg-white text-gray-700 outline-none focus:border-indigo-300 placeholder:text-gray-300"
        />
      </div>
    </div>
  </template>
</template>
