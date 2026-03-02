<script setup lang="ts">
import { computed } from 'vue'
import type { PostEntry, UpdatePost, TagInfo } from '../../api/types'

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

interface FlatRow {
  post: PostEntry
  depth: number
}

// Build a flat list in tree order: roots first (alphabetical), each root
// followed by its direct children (alphabetical), then grandchildren, etc.
// Unknown parents (orphans) are shown at depth 0.
const rows = computed((): FlatRow[] => {
  const slugSet = new Set(props.posts.map(p => p.slug))
  const childrenOf = new Map<string | null, PostEntry[]>()

  for (const post of props.posts) {
    // Treat as root if no parent, or parent slug not found in this filtered set
    const parentKey = post.parent && slugSet.has(post.parent) ? post.parent : null
    if (!childrenOf.has(parentKey)) childrenOf.set(parentKey, [])
    childrenOf.get(parentKey)!.push(post)
  }

  const alpha = (arr: PostEntry[]) =>
    arr.slice().sort((a, b) => a.title.localeCompare(b.title))

  const result: FlatRow[] = []
  function walk(parentKey: string | null, depth: number) {
    for (const post of alpha(childrenOf.get(parentKey) ?? [])) {
      result.push({ post, depth })
      walk(post.slug, depth + 1)
    }
  }
  walk(null, 0)
  return result
})
</script>

<template>
  <div class="bg-white rounded-lg border border-gray-200 overflow-hidden">
    <div v-if="rows.length === 0" class="text-sm text-gray-400 py-12 text-center">
      No pages yet.
    </div>
    <div v-else class="divide-y divide-gray-100">
      <div
        v-for="{ post, depth } in rows"
        :key="`${post.space}/${post.category}/${post.slug}`"
        class="flex items-center gap-2 py-2.5 hover:bg-gray-50 transition-colors group"
        :style="{ paddingLeft: `${16 + depth * 20}px`, paddingRight: '16px' }"
      >
        <div v-if="depth > 0" class="w-4 h-px bg-gray-300 shrink-0"></div>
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
