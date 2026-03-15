<script setup lang="ts">
import { ref, watch } from 'vue'
import type { VersionEntry, MediaEntry } from '@/api/types'
import PostMediaPanel from './PostMediaPanel.vue'
import HistoryPanel from './HistoryPanel.vue'
import LibraryBlock from './LibraryBlock.vue'

const STORAGE_KEY = 'sakka-sidebar-tab'

const props = defineProps<{
  /** Post body text (for media panel) */
  body: string
  /** Whether the post is being edited (enables history tab) */
  isEditing: boolean
  // Media
  mediaItems: MediaEntry[]
  mediaLoading: boolean
  // History
  historyEntries: VersionEntry[]
  historyLoading: boolean
  activeVersionId: string | null
  diffLoading: boolean
}>()

const emit = defineEmits<{
  'media-insert': [url: string]
  'media-find': [media: MediaEntry]
  'media-changed': []
  'enter-diff': [entry: VersionEntry]
  'load-history': []
  'load-media': []
  close: []
}>()

type SidebarTab = 'media' | 'history' | 'library'

const activeTab = ref<SidebarTab>(
  (localStorage.getItem(STORAGE_KEY) as SidebarTab) || 'media'
)

watch(activeTab, (tab) => {
  localStorage.setItem(STORAGE_KEY, tab)
  if (tab === 'history') emit('load-history')
  if (tab === 'media') emit('load-media')
})

// Load data for the initially active tab on mount
if (activeTab.value === 'media') emit('load-media')
if (activeTab.value === 'history' && props.isEditing) emit('load-history')

const tabs: { key: SidebarTab; icon: string; title: string; editOnly?: boolean }[] = [
  { key: 'media', icon: 'i-carbon-image', title: 'Post media' },
  { key: 'history', icon: 'i-carbon-recently-viewed', title: 'History', editOnly: true },
  { key: 'library', icon: 'i-carbon-code', title: 'Library' },
]
</script>

<template>
  <div class="w-76 border-l border-gray-200 bg-white flex flex-col shrink-0 overflow-hidden">
    <!-- Tab strip -->
    <div class="flex border-b border-gray-200 bg-gray-50/80 shrink-0">
      <template v-for="tab in tabs" :key="tab.key">
        <button
          v-if="!tab.editOnly || isEditing"
          class="flex-1 flex items-center justify-center py-2 border-b-2 transition-colors border-none bg-transparent cursor-pointer"
          :class="activeTab === tab.key
            ? 'border-b-indigo-500 text-indigo-600'
            : 'border-b-transparent text-gray-400 hover:text-gray-600 hover:bg-gray-100'"
          :title="tab.title"
          @click="activeTab = tab.key"
        >
          <div :class="tab.icon" class="text-base"></div>
        </button>
      </template>
      <button
        class="px-2 flex items-center justify-center text-gray-300 hover:text-gray-500 bg-transparent border-none cursor-pointer transition-colors"
        title="Close sidebar"
        @click="emit('close')"
      >
        <div class="i-carbon-close text-sm"></div>
      </button>
    </div>

    <!-- Tab content -->
    <div class="flex-1 overflow-hidden flex flex-col">
      <PostMediaPanel
        v-if="activeTab === 'media'"
        :body="body"
        :media-items="mediaItems"
        :loading="mediaLoading"
        class="flex-1"
        @insert="emit('media-insert', $event)"
        @find="emit('media-find', $event)"
        @media-changed="emit('media-changed')"
      />

      <HistoryPanel
        v-if="activeTab === 'history' && isEditing"
        :entries="historyEntries"
        :loading="historyLoading"
        :active-version-id="activeVersionId"
        :diff-loading="diffLoading"
        class="flex-1"
        @enter-diff="emit('enter-diff', $event)"
      />

      <LibraryBlock
        v-if="activeTab === 'library'"
        zone="panel"
        class="flex-1 overflow-y-auto"
      />
    </div>
  </div>
</template>
