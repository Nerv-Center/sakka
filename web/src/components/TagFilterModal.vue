<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted } from 'vue'
import type { TagInfo } from '../api/types'

const props = defineProps<{
  allTags: TagInfo[]
  includeTags: string[]
  excludeTags: string[]
}>()

const emit = defineEmits<{
  'update:includeTags': [tags: string[]]
  'update:excludeTags': [tags: string[]]
  close: []
}>()

const search = ref('')

const filteredTags = computed(() => {
  const q = search.value.toLowerCase().trim()
  if (!q) return props.allTags
  return props.allTags.filter(t => t.name.toLowerCase().includes(q))
})

function getState(tag: string): 'neutral' | 'include' | 'exclude' {
  if (props.includeTags.includes(tag)) return 'include'
  if (props.excludeTags.includes(tag)) return 'exclude'
  return 'neutral'
}

function cycleTag(tag: string) {
  const state = getState(tag)
  if (state === 'neutral') {
    emit('update:includeTags', [...props.includeTags, tag])
  } else if (state === 'include') {
    emit('update:includeTags', props.includeTags.filter(t => t !== tag))
    emit('update:excludeTags', [...props.excludeTags, tag])
  } else {
    emit('update:excludeTags', props.excludeTags.filter(t => t !== tag))
  }
}

function removeInclude(tag: string) {
  emit('update:includeTags', props.includeTags.filter(t => t !== tag))
}

function removeExclude(tag: string) {
  emit('update:excludeTags', props.excludeTags.filter(t => t !== tag))
}

function clearAll() {
  emit('update:includeTags', [])
  emit('update:excludeTags', [])
}

const hasSelections = computed(() =>
  props.includeTags.length > 0 || props.excludeTags.length > 0
)

function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape') emit('close')
}

onMounted(() => document.addEventListener('keydown', handleKeydown))
onUnmounted(() => document.removeEventListener('keydown', handleKeydown))
</script>

<template>
  <Teleport to="body">
    <div
      class="fixed inset-0 z-[9998] flex items-center justify-center"
    >
      <!-- Backdrop -->
      <div class="absolute inset-0 bg-black/40" @mousedown="emit('close')"></div>

      <!-- Modal -->
      <div class="relative bg-white rounded-lg shadow-xl w-[400px] max-h-[70vh] flex flex-col">
        <!-- Header -->
        <div class="px-5 py-3 border-b border-gray-200 flex items-center gap-3 shrink-0">
          <h2 class="text-sm font-semibold text-gray-900">Filter by Tags</h2>
          <div class="flex-1"></div>
          <button
            v-if="hasSelections"
            class="text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer underline"
            @click="clearAll"
          >
            Clear all
          </button>
          <button
            class="text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-1"
            @click="emit('close')"
          >
            <div class="i-carbon-close text-lg"></div>
          </button>
        </div>

        <!-- Search -->
        <div class="px-5 py-3 border-b border-gray-100 shrink-0">
          <div class="relative">
            <div class="i-carbon-search absolute left-2.5 top-1/2 -translate-y-1/2 text-gray-400 text-sm pointer-events-none"></div>
            <input
              v-model="search"
              type="text"
              placeholder="Search tags..."
              class="w-full pl-8 pr-3 py-1.5 text-xs rounded border border-gray-300 bg-white outline-none focus:border-indigo-400"
              autofocus
            >
          </div>
        </div>

        <!-- Tag list -->
        <div class="flex-1 overflow-y-auto py-1">
          <div v-if="filteredTags.length === 0" class="text-xs text-gray-400 text-center py-6">
            No tags found.
          </div>
          <button
            v-for="tag in filteredTags"
            :key="tag.name"
            class="w-full flex items-center gap-2.5 px-5 py-2 text-left border-none cursor-pointer transition-colors text-sm"
            :class="{
              'bg-teal-50 text-teal-700 hover:bg-teal-100': getState(tag.name) === 'include',
              'bg-red-50 text-red-700 hover:bg-red-100': getState(tag.name) === 'exclude',
              'bg-transparent text-gray-700 hover:bg-gray-50': getState(tag.name) === 'neutral',
            }"
            :title="getState(tag.name) === 'neutral' ? 'Click to include' : getState(tag.name) === 'include' ? 'Click to exclude' : 'Click to clear'"
            @click="cycleTag(tag.name)"
          >
            <!-- State icon -->
            <div
              class="w-4 h-4 shrink-0 flex items-center justify-center"
            >
              <div
                v-if="getState(tag.name) === 'include'"
                class="i-carbon-checkmark text-teal-600 text-sm"
              ></div>
              <div
                v-else-if="getState(tag.name) === 'exclude'"
                class="i-carbon-close text-red-600 text-sm"
              ></div>
              <div
                v-else
                class="w-2 h-2 rounded-full border border-gray-300"
              ></div>
            </div>

            <!-- Tag name -->
            <span class="flex-1 truncate">{{ tag.name }}</span>

            <!-- Count -->
            <span
              class="text-xs shrink-0"
              :class="{
                'text-teal-500': getState(tag.name) === 'include',
                'text-red-400': getState(tag.name) === 'exclude',
                'text-gray-400': getState(tag.name) === 'neutral',
              }"
            >{{ tag.count }}</span>
          </button>
        </div>

        <!-- Footer: active selections -->
        <div
          v-if="hasSelections"
          class="px-5 py-3 border-t border-gray-200 shrink-0"
        >
          <div class="flex flex-wrap gap-1.5">
            <span
              v-for="tag in includeTags"
              :key="'inc-' + tag"
              class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-teal-50 text-teal-700"
            >
              +{{ tag }}
              <button
                class="text-teal-400 hover:text-teal-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
                @click.stop="removeInclude(tag)"
              >&times;</button>
            </span>
            <span
              v-for="tag in excludeTags"
              :key="'exc-' + tag"
              class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-red-50 text-red-700"
            >
              -{{ tag }}
              <button
                class="text-red-400 hover:text-red-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
                @click.stop="removeExclude(tag)"
              >&times;</button>
            </span>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>
