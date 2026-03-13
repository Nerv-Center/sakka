<script setup lang="ts">
import { onMounted, onBeforeUnmount } from 'vue'

export interface UiEditorGroup {
  key: string
  label: string
  icon: string
}

const props = defineProps<{
  groups: UiEditorGroup[]
  activeGroup: string
  readOnly?: boolean
  isDirty: boolean
  saving: boolean
  saveStatus: 'idle' | 'saved' | 'error'
  building?: boolean
  hideConfig?: boolean
}>()

const emit = defineEmits<{
  'update:activeGroup': [key: string]
  save: []
  reset: []
  'refresh-preview': []
}>()

function handleKeydown(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key === 's') {
    e.preventDefault()
    emit('save')
  }
}

onMounted(() => window.addEventListener('keydown', handleKeydown))
onBeforeUnmount(() => window.removeEventListener('keydown', handleKeydown))
</script>

<template>
  <div class="flex-1 flex flex-col overflow-hidden">
    <!-- Toolbar -->
    <div class="px-4 py-2 bg-white border-b border-gray-200 flex items-center gap-3 shrink-0">
      <slot name="toolbar-start" />

      <div class="flex-1"></div>

      <!-- Save status -->
      <span class="text-xs text-gray-400" v-if="saveStatus === 'saved' && !isDirty">
        <span class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 mr-1"></span>Saved
      </span>
      <span class="text-xs text-amber-500" v-else-if="!readOnly && isDirty">
        Unsaved changes
      </span>

      <!-- Building indicator -->
      <span v-if="building" class="text-xs text-indigo-500 flex items-center gap-1">
        <div class="i-carbon-renew text-sm animate-spin"></div>
        Building...
      </span>

      <!-- Refresh preview -->
      <button
        class="text-xs px-2.5 py-1 rounded-md border border-gray-300 text-gray-500 bg-white hover:bg-gray-50 cursor-pointer transition-colors flex items-center gap-1"
        @click="emit('refresh-preview')"
      >
        <div class="i-carbon-renew text-sm"></div>
        Refresh
      </button>

      <!-- Reset -->
      <button
        v-if="!readOnly && isDirty"
        class="text-xs px-2.5 py-1 rounded-md border border-gray-300 text-gray-500 bg-white hover:bg-gray-50 cursor-pointer transition-colors"
        @click="emit('reset')"
      >
        Reset
      </button>

      <!-- Save -->
      <button
        v-if="!readOnly"
        class="btn-primary flex items-center gap-1.5"
        :disabled="!isDirty || saving"
        @click="emit('save')"
      >
        <div v-if="saving" class="i-carbon-renew text-base animate-spin"></div>
        {{ saving ? 'Saving...' : 'Save' }}
      </button>
    </div>

    <!-- Body: left group nav + right panel -->
    <div class="flex-1 flex overflow-hidden">
      <!-- Left: group nav -->
      <div v-if="groups.length > 1" class="w-14 border-r border-gray-200 bg-white shrink-0 flex flex-col items-center py-2 gap-1" data-group-tabs>
        <button
          v-for="group in groups"
          :key="group.key"
          class="w-10 h-10 rounded-lg flex flex-col items-center justify-center gap-0.5 transition-colors border-none"
          :class="activeGroup === group.key
            ? 'bg-indigo-50 text-indigo-700'
            : 'bg-transparent text-gray-400 hover:bg-gray-50 hover:text-gray-600 cursor-pointer'"
          :title="group.label"
          @click="emit('update:activeGroup', group.key)"
        >
          <div :class="group.icon" class="text-base"></div>
          <span class="text-[9px] leading-none">{{ group.label }}</span>
        </button>
      </div>

      <!-- Right: preview + config panel -->
      <div class="flex-1 flex flex-col overflow-hidden">
        <!-- Preview area -->
        <div class="flex-1 flex flex-col min-h-0">
          <div class="px-3 py-1.5 border-b border-gray-100 text-xs text-gray-400 flex items-center gap-2 shrink-0">
            Preview
            <span v-if="building" class="text-amber-500">Rebuilding...</span>
          </div>
          <slot name="preview" />
        </div>

        <!-- Config panel -->
        <div
          v-if="!hideConfig"
          class="h-48 shrink-0 border-t border-gray-200 bg-white overflow-y-auto"
          data-settings-detail
        >
          <div class="px-4 py-3">
            <slot name="config" />
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
