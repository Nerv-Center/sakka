<script setup lang="ts">
import { ref, nextTick } from 'vue'
import { useEditorState } from '@/composables/useEditorState'
import { useLocale } from '@/composables/useLocale'

defineProps<{
  saving: boolean
  canSave: boolean
  isDirty: boolean
  isEditing: boolean
  showPreview: boolean
  showSidebar: boolean
  showMetadata: boolean
  postStatus: 'draft' | 'scheduled' | 'published'
  hasScheduledDate: boolean
}>()

const emit = defineEmits<{
  'go-back': []
  'navigate': [query: { space?: string; category?: string }]
  'toggle-preview': []
  'toggle-sidebar': []
  'toggle-metadata': []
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

const { selectedSpace, selectedCategory, slug, customSlug, slugEditing, date, clientSlugify } = useEditorState()
const { formatDate } = useLocale()

const slugInputRef = ref<HTMLInputElement | null>(null)

async function startSlugEdit() {
  customSlug.value = slug.value
  slugEditing.value = true
  await nextTick()
  slugInputRef.value?.focus()
  slugInputRef.value?.select()
}

function confirmSlugEdit() {
  // Keep slugEditing true — the actual rename happens on save
  // customSlug is already set via the input binding
}

function cancelSlugEdit() {
  slugEditing.value = false
  customSlug.value = ''
}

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

    <!-- Address bar breadcrumb -->
    <div class="path-bar">
      <button
        v-if="selectedSpace"
        class="path-seg"
        :title="`All posts in ${selectedSpace}`"
        @click="emit('navigate', { space: selectedSpace })"
      >{{ selectedSpace }}</button>
      <span v-else class="path-seg-text">…</span>

      <span class="path-sep">/</span>

      <button
        v-if="selectedCategory"
        class="path-seg"
        :title="`${selectedSpace} / ${selectedCategory} posts`"
        @click="emit('navigate', { space: selectedSpace, category: selectedCategory })"
      >{{ selectedCategory }}</button>
      <span v-else class="path-seg-text">…</span>

      <template v-if="slug">
        <span class="path-sep">/</span>
        <!-- Slug: inline edit mode -->
        <template v-if="slugEditing">
          <input
            ref="slugInputRef"
            :value="customSlug"
            class="slug-input"
            placeholder="slug"
            @input="customSlug = clientSlugify(($event.target as HTMLInputElement).value)"
            @keydown.enter="confirmSlugEdit"
            @keydown.escape="cancelSlugEdit"
          >
          <button class="slug-action slug-ok" title="Confirm" @click="confirmSlugEdit">
            <div class="i-carbon-checkmark text-[11px]"></div>
          </button>
          <button class="slug-action slug-cancel" title="Cancel" @click="cancelSlugEdit">
            <div class="i-carbon-close text-[11px]"></div>
          </button>
        </template>
        <!-- Slug: display mode -->
        <template v-else>
          <span class="path-seg-text path-seg-current">{{ slug }}</span>
          <button
            v-if="isEditing"
            class="slug-edit-btn"
            title="Rename slug"
            @click="startSlugEdit"
          >
            <div class="i-carbon-edit text-[11px]"></div>
          </button>
        </template>
      </template>
    </div>

    <span v-if="date" class="text-xs text-gray-300 shrink-0">&middot; {{ formatDate(date) }}</span>

    <div class="flex-1"></div>

    <!-- Preview toggle -->
    <!-- Metadata toggle -->
    <button
      class="w-7.5 h-7.5 rounded-md border-none cursor-pointer flex items-center justify-center transition-colors"
      :class="showMetadata
        ? 'bg-indigo-50 text-indigo-600'
        : 'bg-transparent text-gray-400 hover:bg-gray-100 hover:text-gray-600'"
      :title="showMetadata ? 'Hide metadata fields' : 'Show metadata fields'"
      @click="emit('toggle-metadata')"
    >
      <div :class="showMetadata ? 'i-sakka-meta-collapse' : 'i-sakka-meta-expand'" class="text-base"></div>
    </button>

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
.path-bar {
  display: flex;
  align-items: center;
  gap: 2px;
  border: 1px solid #e5e7eb;
  border-radius: 6px;
  padding: 2px 4px;
  min-width: 0;
}

.path-seg {
  font-size: 12px;
  padding: 2px 8px;
  border-radius: 4px;
  border: none;
  background: transparent;
  color: #6b7280;
  cursor: pointer;
  white-space: nowrap;
  transition: all 0.15s;
}
.path-seg:hover {
  background: #e0e7ff;
  color: #4338ca;
}

.path-seg-text {
  font-size: 12px;
  padding: 2px 8px;
  color: #6b7280;
  white-space: nowrap;
}

.path-seg-current {
  color: #374151;
  font-weight: 500;
}

.path-sep {
  color: #d1d5db;
  font-size: 12px;
  user-select: none;
}

.slug-edit-btn {
  width: 18px;
  height: 18px;
  border-radius: 4px;
  border: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  color: #d1d5db;
  background: transparent;
  transition: all 0.15s;
  flex-shrink: 0;
}
.slug-edit-btn:hover {
  color: #6366f1;
  background: #eef2ff;
}

.slug-input {
  font-size: 12px;
  font-weight: 500;
  font-family: ui-monospace, 'SF Mono', 'Cascadia Code', monospace;
  padding: 2px 6px;
  border-radius: 4px;
  border: 1px solid #fbbf24;
  background: #fffbeb;
  outline: none;
  color: #374151;
  min-width: 60px;
  max-width: 200px;
}
.slug-input:focus {
  border-color: #f59e0b;
  box-shadow: 0 0 0 2px rgba(245, 158, 11, 0.15);
}

.slug-action {
  width: 20px;
  height: 20px;
  border-radius: 4px;
  border: none;
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: all 0.1s;
}
.slug-ok {
  background: #dcfce7;
  color: #16a34a;
}
.slug-ok:hover {
  background: #bbf7d0;
}
.slug-cancel {
  background: #fee2e2;
  color: #dc2626;
}
.slug-cancel:hover {
  background: #fecaca;
}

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
