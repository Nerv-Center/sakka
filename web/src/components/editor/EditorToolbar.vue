<script setup lang="ts">
import { ref } from 'vue'
import { useEditorState } from '@/composables/useEditorState'
import { useLocale } from '@/composables/useLocale'

defineProps<{
  saving: boolean
  canSave: boolean
  isDirty: boolean
  isEditing: boolean
  showPreview: boolean
  showSidebar: boolean
  postStatus: 'draft' | 'scheduled' | 'published'
  hasScheduledDate: boolean
}>()

const emit = defineEmits<{
  'go-back': []
  'toggle-preview': []
  'toggle-sidebar': []
  'toggle-layout': []
  'delete': []
  'save-draft': []
  'publish': []
  'schedule': []
  'update': []
  'open-publish-settings': []
  'open-license': []
  'open-cover': []
  'open-editor-settings': []
}>()

const { selectedSpace, selectedCategory, slug, date } = useEditorState()
const { formatDate } = useLocale()

const menuOpen = ref(false)

function closeMenu() {
  menuOpen.value = false
}

function menuAction(action: string) {
  closeMenu()
  emit(action as any)
}
</script>

<template>
  <div class="px-3 py-1.5 bg-white border-b border-gray-200 flex items-center gap-2 shrink-0">
    <!-- Back -->
    <button
      class="text-gray-400 hover:text-gray-700 bg-transparent border-none cursor-pointer flex items-center p-1 rounded hover:bg-gray-100 transition-colors"
      @click="emit('go-back')"
      title="Back to posts"
    >
      <div class="i-carbon-arrow-left text-lg"></div>
    </button>

    <!-- Breadcrumb -->
    <div class="flex items-center gap-1 text-xs text-gray-400 min-w-0">
      <span class="truncate">{{ selectedSpace || '…' }}</span>
      <span>/</span>
      <span class="truncate">{{ selectedCategory || '…' }}</span>
      <template v-if="slug">
        <span>/</span>
        <span class="text-gray-600 font-medium truncate">{{ slug }}</span>
      </template>
      <span v-if="date" class="text-gray-300 ml-1">&middot;</span>
      <span v-if="date" class="text-gray-300 shrink-0">{{ formatDate(date) }}</span>
    </div>

    <div class="flex-1"></div>

    <!-- Preview toggle -->
    <button
      class="w-7.5 h-7.5 rounded-md border-none cursor-pointer flex items-center justify-center transition-colors"
      :class="showPreview
        ? 'bg-indigo-50 text-indigo-600'
        : 'bg-transparent text-gray-400 hover:bg-gray-100 hover:text-gray-600'"
      :title="showPreview ? 'Close preview (Ctrl+Shift+P)' : 'Open preview (Ctrl+Shift+P)'"
      @click="emit('toggle-preview')"
    >
      <div class="i-carbon-view text-base"></div>
    </button>

    <!-- Sidebar toggle -->
    <button
      class="w-7.5 h-7.5 rounded-md border-none cursor-pointer flex items-center justify-center transition-colors"
      :class="showSidebar
        ? 'bg-indigo-50 text-indigo-600'
        : 'bg-transparent text-gray-400 hover:bg-gray-100 hover:text-gray-600'"
      :title="showSidebar ? 'Close sidebar' : 'Open sidebar'"
      @click="emit('toggle-sidebar')"
    >
      <div class="i-carbon-side-panel-close text-base"></div>
    </button>

    <div class="w-px h-5 bg-gray-200 mx-0.5"></div>

    <!-- Overflow menu -->
    <div class="relative">
      <button
        class="w-7.5 h-7.5 rounded-md border-none cursor-pointer flex items-center justify-center transition-colors"
        :class="menuOpen
          ? 'bg-gray-100 text-gray-700'
          : 'bg-transparent text-gray-400 hover:bg-gray-100 hover:text-gray-600'"
        title="More options"
        @click="menuOpen = !menuOpen"
      >
        <div class="i-carbon-overflow-menu-horizontal text-base"></div>
      </button>

      <!-- Dropdown -->
      <Teleport to="body">
        <div v-if="menuOpen" class="fixed inset-0 z-50" @click="closeMenu">
          <div
            class="absolute bg-white border border-gray-200 rounded-lg shadow-lg min-w-52 py-1 z-50"
            :style="{ top: '44px', right: '12px' }"
            @click.stop
          >
            <div class="px-3 pt-1.5 pb-1 text-[10px] text-gray-400 uppercase tracking-wide">Post settings</div>
            <button class="dd-item" @click="menuAction('open-publish-settings')">
              <div class="i-carbon-send text-sm text-gray-400 w-4"></div>
              Publish settings
            </button>
            <button class="dd-item" @click="menuAction('open-license')">
              <div class="i-carbon-license text-sm text-gray-400 w-4"></div>
              License
            </button>
            <button class="dd-item" @click="menuAction('open-cover')">
              <div class="i-carbon-image text-sm text-gray-400 w-4"></div>
              Cover image
            </button>

            <div class="h-px bg-gray-100 my-1"></div>
            <div class="px-3 pt-1.5 pb-1 text-[10px] text-gray-400 uppercase tracking-wide">Editor</div>
            <button class="dd-item" @click="menuAction('toggle-layout')">
              <div class="i-carbon-settings-adjust text-sm text-gray-400 w-4"></div>
              Layout editor
            </button>
            <button class="dd-item" @click="menuAction('open-editor-settings')">
              <div class="i-carbon-settings text-sm text-gray-400 w-4"></div>
              Editor settings
            </button>

            <template v-if="isEditing">
              <div class="h-px bg-gray-100 my-1"></div>
              <button class="dd-item text-red-500 hover:bg-red-50!" @click="menuAction('delete')">
                <div class="i-carbon-trash-can text-sm w-4"></div>
                Move to trash
              </button>
            </template>
          </div>
        </div>
      </Teleport>
    </div>

    <div class="w-px h-5 bg-gray-200 mx-0.5"></div>

    <!-- Save actions -->
    <template v-if="postStatus === 'draft'">
      <button
        class="btn-secondary text-xs! flex items-center gap-1.5"
        :disabled="!canSave || (isEditing && !isDirty)"
        @click="emit('save-draft')"
      >
        <div v-if="saving" class="i-carbon-renew text-sm animate-spin"></div>
        {{ saving ? 'Saving…' : 'Save Draft' }}
      </button>
      <button
        class="btn-primary text-xs! flex items-center gap-1.5"
        :disabled="!canSave"
        @click="hasScheduledDate ? emit('schedule') : emit('publish')"
      >
        {{ hasScheduledDate ? 'Schedule' : 'Publish' }}
      </button>
    </template>
    <template v-else>
      <button
        class="btn-primary text-xs! flex items-center gap-1.5"
        :disabled="!canSave || !isDirty"
        @click="emit('update')"
      >
        <div v-if="saving" class="i-carbon-renew text-sm animate-spin"></div>
        {{ saving ? 'Saving…' : 'Save' }}
      </button>
    </template>
  </div>
</template>

<style scoped>
.dd-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 6px 12px;
  border: none;
  background: none;
  cursor: pointer;
  font-size: 12px;
  color: #374151;
  text-align: left;
  border-radius: 0;
  transition: background 0.1s;
}
.dd-item:hover {
  background: #f3f4f6;
}
</style>
