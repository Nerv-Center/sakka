<script setup lang="ts">
import { ref, watch, computed } from 'vue'
import type { VersionEntry, MediaEntry } from '@/api/types'
import MediaBrowser from './MediaBrowser.vue'
import HistoryPanel from './HistoryPanel.vue'
import LibraryBlock from './LibraryBlock.vue'
import { useEditorState } from '@/composables/useEditorState'

const { selectedSpace } = useEditorState()

const TAB_KEY = 'sakka-sidebar-tab'
const SIDE_KEY = 'sakka-sidebar-side'
const MODE_KEY = 'sakka-sidebar-mode'

const props = defineProps<{
  body: string
  isEditing: boolean
  forceFloating?: boolean
  mediaItems: MediaEntry[]
  mediaLoading: boolean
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
const activeTab = ref<SidebarTab>((localStorage.getItem(TAB_KEY) as SidebarTab) || 'media')

watch(activeTab, (tab) => {
  localStorage.setItem(TAB_KEY, tab)
  if (tab === 'history') emit('load-history')
  if (tab === 'media') emit('load-media')
})

if (activeTab.value === 'media') emit('load-media')
if (activeTab.value === 'history' && props.isEditing) emit('load-history')

const tabs: { key: SidebarTab; icon: string; title: string; editOnly?: boolean }[] = [
  { key: 'media', icon: 'i-carbon-image', title: 'Post media' },
  { key: 'history', icon: 'i-carbon-recently-viewed', title: 'History', editOnly: true },
  { key: 'library', icon: 'i-carbon-code', title: 'Library' },
]

type SidebarSide = 'left' | 'right'
const side = ref<SidebarSide>((localStorage.getItem(SIDE_KEY) as SidebarSide) || 'right')

function toggleSide() {
  side.value = side.value === 'right' ? 'left' : 'right'
  localStorage.setItem(SIDE_KEY, side.value)
}

type SidebarMode = 'inline' | 'floating'
const mode = ref<SidebarMode>((localStorage.getItem(MODE_KEY) as SidebarMode) || 'inline')

function toggleMode() {
  mode.value = mode.value === 'inline' ? 'floating' : 'inline'
  localStorage.setItem(MODE_KEY, mode.value)
  emit('close')
}

const isFloating = computed(() => props.forceFloating || mode.value === 'floating')
</script>

<template>
  <!--
    Single root element. In floating mode it's an absolute overlay container.
    In inline mode it's the panel itself as a flex child.
  -->
  <div
    v-if="isFloating"
    class="absolute inset-0 z-20"
  >
    <!-- Backdrop -->
    <div class="absolute inset-0 bg-black/8" @click="emit('close')"></div>
    <!-- Panel -->
    <div
      class="absolute top-0 bottom-0 z-10 w-76 bg-white flex flex-col overflow-hidden shadow-xl"
      :class="side === 'left' ? 'left-0 border-r border-gray-200' : 'right-0 border-l border-gray-200'"
    >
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
          v-if="!forceFloating"
          class="px-1.5 flex items-center justify-center text-indigo-400 hover:text-indigo-500 bg-transparent border-none cursor-pointer transition-colors"
          title="Switch to inline sidebar"
          @click="toggleMode"
        >
          <div class="i-carbon-popup text-sm"></div>
        </button>
        <button
          class="px-1.5 flex items-center justify-center text-gray-300 hover:text-gray-500 bg-transparent border-none cursor-pointer transition-colors"
          :title="side === 'right' ? 'Move to left' : 'Move to right'"
          @click="toggleSide"
        >
          <div :class="side === 'right' ? 'i-carbon-arrow-left' : 'i-carbon-arrow-right'" class="text-[11px]"></div>
        </button>
        <button
          class="px-1.5 flex items-center justify-center text-gray-300 hover:text-gray-500 bg-transparent border-none cursor-pointer transition-colors"
          title="Close sidebar"
          @click="emit('close')"
        >
          <div class="i-carbon-close text-sm"></div>
        </button>
      </div>
      <!-- Content -->
      <div class="flex-1 overflow-hidden flex flex-col">
        <MediaBrowser v-if="activeTab === 'media'" :body="body" :media-items="mediaItems" :loading="mediaLoading" :space="selectedSpace" class="flex-1" @select="emit('media-insert', $event)" @find="emit('media-find', $event)" @media-changed="emit('media-changed')" />
        <HistoryPanel v-if="activeTab === 'history' && isEditing" :entries="historyEntries" :loading="historyLoading" :active-version-id="activeVersionId" :diff-loading="diffLoading" class="flex-1" @enter-diff="emit('enter-diff', $event)" />
        <LibraryBlock v-if="activeTab === 'library'" zone="panel" class="flex-1 overflow-y-auto" />
      </div>
    </div>
  </div>

  <!-- INLINE MODE: direct flex child -->
  <div
    v-else
    class="w-76 bg-white flex flex-col overflow-hidden shrink-0"
    :class="side === 'left' ? 'order-first border-r border-gray-200' : 'order-last border-l border-gray-200'"
  >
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
        class="px-1.5 flex items-center justify-center text-gray-300 hover:text-gray-500 bg-transparent border-none cursor-pointer transition-colors"
        title="Switch to floating sidebar"
        @click="toggleMode"
      >
        <div class="i-carbon-side-panel-close text-sm"></div>
      </button>
      <button
        class="px-1.5 flex items-center justify-center text-gray-300 hover:text-gray-500 bg-transparent border-none cursor-pointer transition-colors"
        :title="side === 'right' ? 'Move to left' : 'Move to right'"
        @click="toggleSide"
      >
        <div :class="side === 'right' ? 'i-carbon-arrow-left' : 'i-carbon-arrow-right'" class="text-[11px]"></div>
      </button>
      <button
        class="px-1.5 flex items-center justify-center text-gray-300 hover:text-gray-500 bg-transparent border-none cursor-pointer transition-colors"
        title="Close sidebar"
        @click="emit('close')"
      >
        <div class="i-carbon-close text-sm"></div>
      </button>
    </div>
    <!-- Content -->
    <div class="flex-1 overflow-hidden flex flex-col">
      <PostMediaPanel v-if="activeTab === 'media'" :body="body" :media-items="mediaItems" :loading="mediaLoading" class="flex-1" @insert="emit('media-insert', $event)" @find="emit('media-find', $event)" @media-changed="emit('media-changed')" />
      <HistoryPanel v-if="activeTab === 'history' && isEditing" :entries="historyEntries" :loading="historyLoading" :active-version-id="activeVersionId" :diff-loading="diffLoading" class="flex-1" @enter-diff="emit('enter-diff', $event)" />
      <LibraryBlock v-if="activeTab === 'library'" zone="panel" class="flex-1 overflow-y-auto" />
    </div>
  </div>
</template>
