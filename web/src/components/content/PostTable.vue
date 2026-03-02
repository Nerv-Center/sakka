<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import type { PostEntry, UpdatePost, TagInfo } from '../../api/types'
import { useLocale } from '../../composables/useLocale'
import QuickEditRow from './QuickEditRow.vue'

const { formatDate } = useLocale()

const props = defineProps<{
  posts: PostEntry[]
  includeTags: string[]
  excludeTags: string[]
  allTags: TagInfo[]
  spaceTypeMap?: Record<string, string>
  quickEditSaving: boolean
}>()

const emit = defineEmits<{
  open: [post: PostEntry]
  move: [posts: PostEntry[]]
  delete: [posts: PostEntry[]]
  'toggle-include-tag': [tag: string]
  update: [post: PostEntry, data: UpdatePost]
}>()

// --- Sort ---

const sortBy = ref<'date' | 'title' | 'location'>('date')
const sortDir = ref<'asc' | 'desc'>('desc')

const sortedPosts = computed(() => {
  const result = [...props.posts]
  result.sort((a, b) => {
    let cmp = 0
    if (sortBy.value === 'date') {
      cmp = a.date.localeCompare(b.date)
    } else if (sortBy.value === 'title') {
      cmp = a.title.localeCompare(b.title)
    } else if (sortBy.value === 'location') {
      cmp = `${a.space}/${a.category}`.localeCompare(`${b.space}/${b.category}`)
    }
    return sortDir.value === 'asc' ? cmp : -cmp
  })
  return result
})

function toggleSort(col: 'date' | 'title' | 'location') {
  if (sortBy.value === col) {
    sortDir.value = sortDir.value === 'asc' ? 'desc' : 'asc'
  } else {
    sortBy.value = col
    sortDir.value = col === 'title' || col === 'location' ? 'asc' : 'desc'
  }
}

// --- Selection ---

function postKey(p: PostEntry) {
  return `${p.space}/${p.category}/${p.slug}`
}

const selected = ref(new Set<string>())

const allSelected = computed(() =>
  sortedPosts.value.length > 0 && sortedPosts.value.every(p => selected.value.has(postKey(p)))
)

// Clean up selection when posts change (e.g. after delete/move)
watch(() => props.posts, (newPosts) => {
  const validKeys = new Set(newPosts.map(postKey))
  const cleaned = new Set([...selected.value].filter(k => validKeys.has(k)))
  if (cleaned.size !== selected.value.size) {
    selected.value = cleaned
  }
})

function toggleSelectAll() {
  if (allSelected.value) {
    selected.value = new Set()
  } else {
    selected.value = new Set(sortedPosts.value.map(postKey))
  }
}

function toggleSelect(post: PostEntry) {
  const key = postKey(post)
  const next = new Set(selected.value)
  if (next.has(key)) next.delete(key)
  else next.add(key)
  selected.value = next
}

function emitMoveSelected() {
  const toMove = sortedPosts.value.filter(p => selected.value.has(postKey(p)))
  if (toMove.length > 0) emit('move', toMove)
}

function emitDeleteSelected() {
  const toDelete = sortedPosts.value.filter(p => selected.value.has(postKey(p)))
  if (toDelete.length > 0) emit('delete', toDelete)
}

// --- Quick edit ---

const editingKey = ref<string | null>(null)

function startQuickEdit(post: PostEntry) {
  editingKey.value = postKey(post)
}

function handleQuickSave(post: PostEntry, data: UpdatePost) {
  emit('update', post, data)
  editingKey.value = null
}
</script>

<template>
  <!-- Bulk action bar -->
  <div
    v-if="selected.size > 0"
    class="flex items-center gap-3 mb-3 px-3 py-2 bg-indigo-50 rounded-md border border-indigo-200"
  >
    <span class="text-sm text-indigo-700 font-medium">{{ selected.size }} selected</span>
    <button
      class="px-2.5 py-1 text-xs rounded-md bg-indigo-500 text-white hover:bg-indigo-600 cursor-pointer transition-colors border-none flex items-center gap-1"
      @click="emitMoveSelected"
    >
      <div class="i-carbon-move text-xs"></div>
      Move
    </button>
    <button
      class="px-2.5 py-1 text-xs rounded-md bg-red-500 text-white hover:bg-red-600 cursor-pointer transition-colors border-none flex items-center gap-1"
      @click="emitDeleteSelected"
    >
      <div class="i-carbon-trash-can text-xs"></div>
      Move to Trash
    </button>
    <button
      class="px-2.5 py-1 text-xs rounded-md border border-indigo-300 text-indigo-600 bg-white hover:bg-indigo-50 cursor-pointer transition-colors"
      @click="selected = new Set()"
    >
      Clear selection
    </button>
  </div>

  <!-- Table -->
  <div class="bg-white rounded-lg border border-gray-200 overflow-hidden">
    <table class="w-full text-sm">
      <thead>
        <tr class="border-b border-gray-200 bg-gray-50">
          <th class="py-2.5 px-3 w-8">
            <input
              type="checkbox"
              :checked="allSelected"
              class="accent-indigo-500 cursor-pointer"
              @change="toggleSelectAll"
            >
          </th>
          <th
            class="text-left py-2.5 px-4 font-medium text-gray-500 w-[40%] cursor-pointer select-none hover:text-gray-700 transition-colors"
            @click="toggleSort('title')"
          >
            Title
            <span v-if="sortBy === 'title'" class="text-indigo-500 ml-0.5">{{ sortDir === 'asc' ? '↑' : '↓' }}</span>
          </th>
          <th
            class="text-left py-2.5 px-4 font-medium text-gray-500 cursor-pointer select-none hover:text-gray-700 transition-colors"
            @click="toggleSort('location')"
          >
            Location
            <span v-if="sortBy === 'location'" class="text-indigo-500 ml-0.5">{{ sortDir === 'asc' ? '↑' : '↓' }}</span>
          </th>
          <th
            class="text-left py-2.5 px-4 font-medium text-gray-500 cursor-pointer select-none hover:text-gray-700 transition-colors"
            @click="toggleSort('date')"
          >
            Date
            <span v-if="sortBy === 'date'" class="text-indigo-500 ml-0.5">{{ sortDir === 'asc' ? '↑' : '↓' }}</span>
          </th>
          <th class="text-left py-2.5 px-4 font-medium text-gray-500">Status</th>
          <th class="text-left py-2.5 px-4 font-medium text-gray-500">Tags</th>
          <th class="w-12"></th>
        </tr>
      </thead>
      <tbody>
        <template v-for="post in sortedPosts" :key="`${post.space}/${post.category}/${post.slug}`">
        <tr
          class="border-b border-gray-100 hover:bg-gray-50 transition-colors"
          :class="[
            selected.has(postKey(post)) ? 'bg-indigo-50/50' : '',
            editingKey === postKey(post) ? 'bg-indigo-50/30' : '',
          ]"
        >
          <td class="py-2.5 px-3">
            <input
              type="checkbox"
              :checked="selected.has(postKey(post))"
              class="accent-indigo-500 cursor-pointer"
              @change="toggleSelect(post)"
            >
          </td>
          <td class="py-2.5 px-4">
            <button
              class="text-left font-medium text-gray-900 hover:text-indigo-600 transition-colors bg-transparent border-none cursor-pointer p-0"
              @click="emit('open', post)"
            >
              {{ post.title }}
            </button>
            <div v-if="post.summary" class="text-xs text-gray-400 mt-0.5 truncate max-w-80">
              {{ post.summary }}
            </div>
          </td>
          <td class="py-2.5 px-4">
            <div class="font-mono text-xs text-gray-500">{{ post.space }}/{{ post.category }}</div>
            <span
              v-if="spaceTypeMap?.[post.space] && spaceTypeMap[post.space] !== 'blog'"
              class="inline-block px-1.5 py-0.5 rounded-full text-[10px] font-medium mt-0.5"
              :class="spaceTypeMap[post.space] === 'wiki'
                ? 'bg-blue-50 text-blue-600'
                : 'bg-amber-50 text-amber-600'"
            >
              {{ spaceTypeMap[post.space] }}
            </span>
          </td>
          <td class="py-2.5 px-4 text-gray-500">{{ formatDate(post.date) }}</td>
          <td class="py-2.5 px-4">
            <div class="flex items-center gap-1 flex-wrap">
              <span
                class="inline-block px-2 py-0.5 rounded-full text-xs font-medium"
                :class="post.draft
                  ? 'bg-amber-50 text-amber-700'
                  : post.publish_at && new Date(post.publish_at) > new Date()
                    ? 'bg-indigo-50 text-indigo-700'
                    : 'bg-emerald-50 text-emerald-700'"
              >
                {{ post.draft ? 'Draft' : post.publish_at && new Date(post.publish_at) > new Date() ? 'Scheduled' : 'Published' }}
              </span>
              <span
                v-if="post.sticky"
                class="inline-block px-1.5 py-0.5 rounded-full text-[10px] font-medium bg-indigo-50 text-indigo-600"
                title="Pinned"
              >
                Pinned
              </span>
              <span
                v-if="post.visibility === 'unlisted'"
                class="inline-block px-1.5 py-0.5 rounded-full text-[10px] font-medium bg-gray-100 text-gray-500"
                title="Unlisted"
              >
                Unlisted
              </span>
            </div>
          </td>
          <td class="py-2.5 px-4">
            <div class="flex flex-wrap gap-1">
              <button
                v-for="tag in post.tags"
                :key="tag"
                class="inline-block px-1.5 py-0.5 rounded text-xs bg-transparent border-none cursor-pointer p-0 transition-colors"
                :class="includeTags.includes(tag)
                  ? 'bg-teal-100 text-teal-700'
                  : excludeTags.includes(tag)
                    ? 'bg-red-100 text-red-700'
                    : 'bg-gray-100 text-gray-600 hover:bg-teal-50 hover:text-teal-600'"
                @click="emit('toggle-include-tag', tag)"
              >
                {{ tag }}
              </button>
            </div>
          </td>
          <td class="py-2.5 px-4 text-right">
            <div class="flex items-center justify-end gap-0.5">
              <button
                class="text-gray-400 hover:text-gray-700 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-100 transition-colors"
                :class="editingKey === postKey(post) ? 'text-indigo-500 bg-indigo-50' : ''"
                @click="editingKey === postKey(post) ? editingKey = null : startQuickEdit(post)"
                title="Quick edit"
              >
                <div class="i-carbon-edit text-sm"></div>
              </button>
              <button
                class="text-gray-400 hover:text-indigo-500 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-indigo-50 transition-colors"
                @click.stop="emit('move', [post])"
                title="Move"
              >
                <div class="i-carbon-move text-sm"></div>
              </button>
              <button
                class="text-gray-400 hover:text-red-500 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-red-50 transition-colors"
                @click.stop="emit('delete', [post])"
                title="Move to Trash"
              >
                <div class="i-carbon-trash-can text-sm"></div>
              </button>
            </div>
          </td>
        </tr>
        <QuickEditRow
          v-if="editingKey === postKey(post)"
          :post="post"
          :all-tags="allTags"
          :saving="quickEditSaving"
          @save="data => handleQuickSave(post, data)"
          @cancel="editingKey = null"
        />
        </template>
      </tbody>
    </table>
  </div>
</template>
