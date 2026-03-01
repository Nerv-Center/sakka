<script setup lang="ts">
import { useEditorLayout } from '../../composables/useEditorLayout'
import { useEditorState } from '../../composables/useEditorState'
import { useLocale } from '../../composables/useLocale'
import { EDITOR_BLOCKS } from '../../editor/blocks'

defineProps<{
  saveStatus: 'idle' | 'saved' | 'unsaved'
  saving: boolean
  canSave: boolean
  isEditing: boolean
  activePanel: string | null
  postStatus: 'draft' | 'scheduled' | 'published'
  hasScheduledDate: boolean
}>()

const { date } = useEditorState()
const { t, formatDate } = useLocale()

const emit = defineEmits<{
  'go-back': []
  'toggle-panel': [id: string]
  'toggle-layout': []
  'delete': []
  'save-draft': []
  'publish': []
  'schedule': []
  'update': []
}>()

const { panelBlocks, layoutEditMode } = useEditorLayout()

function getBlockDef(key: string) {
  return EDITOR_BLOCKS.find(b => b.key === key)
}
</script>

<template>
  <div class="px-4 py-2 bg-white border-b border-gray-200 flex items-center gap-3 shrink-0">
    <button
      class="text-sm text-gray-500 hover:text-gray-900 bg-transparent border-none cursor-pointer flex items-center gap-1 px-2 py-1 rounded hover:bg-gray-100 transition-colors"
      @click="emit('go-back')"
    >
      <div class="i-carbon-arrow-left text-base"></div>
      Posts
    </button>

    <span v-if="date" class="text-xs text-gray-400">{{ t('created') }} {{ formatDate(date) }}</span>

    <div class="flex-1"></div>

    <!-- Save status -->
    <span class="text-xs text-gray-400" v-if="saveStatus === 'saved'">
      <span class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 mr-1"></span>Saved
    </span>
    <span class="text-xs text-amber-500" v-else-if="saveStatus === 'unsaved'">
      Unsaved changes
    </span>

    <!-- Tool panel toggles -->
    <button
      class="text-xs px-2.5 py-1 rounded-md border cursor-pointer transition-colors"
      :class="activePanel === 'preview'
        ? 'border-indigo-300 text-indigo-600 bg-indigo-50'
        : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
      @click="emit('toggle-panel', 'preview')"
    >
      Preview
    </button>

    <button
      class="text-xs px-2.5 py-1 rounded-md border cursor-pointer transition-colors flex items-center gap-1"
      :class="activePanel === 'media'
        ? 'border-indigo-300 text-indigo-600 bg-indigo-50'
        : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
      @click="emit('toggle-panel', 'media')"
    >
      <div class="i-carbon-image text-sm"></div>
      Media
    </button>

    <button
      v-if="isEditing"
      class="text-xs px-2.5 py-1 rounded-md border cursor-pointer transition-colors flex items-center gap-1"
      :class="activePanel === 'history'
        ? 'border-indigo-300 text-indigo-600 bg-indigo-50'
        : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
      @click="emit('toggle-panel', 'history')"
    >
      <div class="i-carbon-recently-viewed text-sm"></div>
      History
    </button>

    <!-- Block panel toggles -->
    <template v-for="bp in panelBlocks" :key="bp.key">
      <button
        class="text-xs px-2.5 py-1 rounded-md border cursor-pointer transition-colors flex items-center gap-1"
        :class="activePanel === bp.key
          ? 'border-indigo-300 text-indigo-600 bg-indigo-50'
          : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
        @click="emit('toggle-panel', bp.key)"
      >
        <div :class="getBlockDef(bp.key)?.icon" class="text-sm"></div>
        {{ getBlockDef(bp.key)?.label }}
      </button>
    </template>

    <!-- Layout toggle -->
    <button
      class="text-xs px-2 py-1 rounded-md border cursor-pointer transition-colors flex items-center gap-1"
      :class="layoutEditMode
        ? 'border-amber-300 text-amber-600 bg-amber-50'
        : 'border-gray-300 text-gray-500 bg-white hover:bg-gray-50'"
      @click="emit('toggle-layout')"
      title="Edit layout (Ctrl+Shift+L)"
    >
      <div class="i-carbon-settings-adjust text-sm"></div>
    </button>

    <!-- Delete (edit mode only) -->
    <button
      v-if="isEditing"
      class="text-xs px-2 py-1 rounded-md border border-gray-300 text-red-500 bg-white hover:bg-red-50 hover:border-red-300 cursor-pointer transition-colors"
      @click="emit('delete')"
    >
      Delete
    </button>

    <!-- Action buttons: context-aware Save Draft / Publish / Schedule / Update -->
    <template v-if="postStatus === 'draft'">
      <!-- Save Draft (muted) -->
      <button
        class="px-3 py-1.5 text-sm rounded-md border border-gray-300 text-gray-600 bg-white hover:bg-gray-50 transition-colors disabled:opacity-50 disabled:cursor-not-allowed flex items-center gap-1.5"
        :disabled="!canSave"
        @click="emit('save-draft')"
      >
        <div v-if="saving" class="i-carbon-renew text-base animate-spin"></div>
        {{ saving ? 'Saving...' : 'Save Draft' }}
      </button>

      <!-- Publish or Schedule (primary) -->
      <button
        class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50 disabled:cursor-not-allowed flex items-center gap-1.5"
        :disabled="!canSave"
        @click="hasScheduledDate ? emit('schedule') : emit('publish')"
      >
        {{ hasScheduledDate ? 'Schedule' : 'Publish' }}
      </button>
    </template>

    <template v-else>
      <!-- Published or Scheduled: single Update button -->
      <button
        class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50 disabled:cursor-not-allowed flex items-center gap-1.5"
        :disabled="!canSave"
        @click="emit('update')"
      >
        <div v-if="saving" class="i-carbon-renew text-base animate-spin"></div>
        {{ saving ? 'Saving...' : 'Update' }}
      </button>
    </template>
  </div>
</template>
