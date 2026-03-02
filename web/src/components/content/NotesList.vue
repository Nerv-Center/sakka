<script setup lang="ts">
import { computed } from 'vue'
import type { PostEntry, UpdatePost, TagInfo } from '../../api/types'
import { useLocale } from '../../composables/useLocale'

const { formatDate } = useLocale()

const props = defineProps<{
  posts: PostEntry[]
  allTags: TagInfo[]
  quickEditSaving: boolean
}>()

const emit = defineEmits<{
  open: [post: PostEntry]
  move: [posts: PostEntry[]]
  delete: [posts: PostEntry[]]
}>()

// Notes: most recent first
const sorted = computed(() =>
  props.posts.slice().sort((a, b) => b.date.localeCompare(a.date))
)
</script>

<template>
  <div class="bg-white rounded-lg border border-gray-200 overflow-hidden">
    <div v-if="sorted.length === 0" class="text-sm text-gray-400 py-12 text-center">
      No notes yet.
    </div>
    <div v-else class="divide-y divide-gray-100">
      <div
        v-for="post in sorted"
        :key="`${post.space}/${post.category}/${post.slug}`"
        class="flex items-center gap-4 py-2.5 px-4 hover:bg-gray-50 transition-colors group"
      >
        <time class="text-xs text-gray-400 tabular-nums shrink-0 w-24">{{ formatDate(post.date) }}</time>
        <button
          class="text-left flex-1 min-w-0 bg-transparent border-none cursor-pointer p-0"
          @click="emit('open', post)"
        >
          <div class="font-medium text-gray-900 hover:text-indigo-600 transition-colors truncate">
            {{ post.title }}
          </div>
          <div v-if="post.summary" class="text-xs text-gray-400 truncate max-w-lg">
            {{ post.summary }}
          </div>
        </button>
        <span
          v-if="post.draft"
          class="text-[10px] px-1.5 py-0.5 rounded-full bg-amber-50 text-amber-700 font-medium shrink-0"
        >Draft</span>
        <div class="flex items-center gap-0.5 opacity-0 group-hover:opacity-100 transition-opacity shrink-0">
          <button
            class="text-gray-400 hover:text-indigo-500 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-indigo-50 transition-colors"
            title="Move"
            @click.stop="emit('move', [post])"
          >
            <div class="i-carbon-move text-sm"></div>
          </button>
          <button
            class="text-gray-400 hover:text-red-500 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-red-50 transition-colors"
            title="Move to Trash"
            @click.stop="emit('delete', [post])"
          >
            <div class="i-carbon-trash-can text-sm"></div>
          </button>
        </div>
      </div>
    </div>
  </div>
</template>
