<script setup lang="ts">
import { ref, computed, onMounted, onBeforeUnmount } from 'vue'
import type { PostEntry, UpdatePost, TagInfo } from '@/api/types'
import { useLocale } from '@/composables/useLocale'
import { useSelection } from '@/composables/useSelection'
import { licenseName } from '@/data/licenses'
import BulkActionBar from '@/components/ui/BulkActionBar.vue'
import Badge from '@/components/ui/Badge.vue'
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

// --- Column visibility ---

type ColumnKey = 'title' | 'location' | 'date' | 'modified' | 'status' | 'tags'

const COLUMNS: { key: ColumnKey; label: string }[] = [
  { key: 'title', label: 'Title' },
  { key: 'location', label: 'Location' },
  { key: 'modified', label: 'Modified' },
  { key: 'date', label: 'Published' },
  { key: 'status', label: 'Status' },
  { key: 'tags', label: 'Tags' },
]

const DEFAULT_VISIBLE: ColumnKey[] = ['title', 'location', 'modified', 'date', 'status', 'tags']

function loadColumns(): Set<ColumnKey> {
  try {
    const raw = localStorage.getItem('sakka-post-columns')
    if (raw) return new Set(JSON.parse(raw) as ColumnKey[])
  } catch { /* ignore */ }
  return new Set(DEFAULT_VISIBLE)
}

const visibleColumns = ref(loadColumns())
const columnMenuOpen = ref(false)

function toggleColumn(key: ColumnKey) {
  // Title is always visible
  if (key === 'title') return
  const set = new Set(visibleColumns.value)
  if (set.has(key)) set.delete(key)
  else set.add(key)
  visibleColumns.value = set
  localStorage.setItem('sakka-post-columns', JSON.stringify([...set]))
}

function isVisible(key: ColumnKey) {
  return visibleColumns.value.has(key)
}

// --- Sort ---

const sortBy = ref<'date' | 'title' | 'location' | 'modified'>('date')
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
    } else if (sortBy.value === 'modified') {
      cmp = (a.modified ?? 0) - (b.modified ?? 0)
    }
    return sortDir.value === 'asc' ? cmp : -cmp
  })
  return result
})

function toggleSort(col: 'date' | 'title' | 'location' | 'modified') {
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

const { selected, allSelected, toggleSelectAll, toggleSelect, clearSelection } =
  useSelection(() => sortedPosts.value, postKey)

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

// Close column menu on outside click
function closeColumnMenu() { columnMenuOpen.value = false }
onMounted(() => document.addEventListener('click', closeColumnMenu))
onBeforeUnmount(() => document.removeEventListener('click', closeColumnMenu))
</script>

<template>
  <!-- Bulk action bar -->
  <BulkActionBar v-if="selected.size > 0" :count="selected.size" @clear="clearSelection">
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
  </BulkActionBar>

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
            class="text-left py-2.5 px-4 font-medium text-gray-500 w-[30%] cursor-pointer select-none hover:text-gray-700 transition-colors"
            @click="toggleSort('title')"
          >
            Title
            <span v-if="sortBy === 'title'" class="text-indigo-500 ml-0.5">{{ sortDir === 'asc' ? '↑' : '↓' }}</span>
          </th>
          <th
            v-if="isVisible('location')"
            class="text-left py-2.5 px-4 font-medium text-gray-500 cursor-pointer select-none hover:text-gray-700 transition-colors"
            @click="toggleSort('location')"
          >
            Location
            <span v-if="sortBy === 'location'" class="text-indigo-500 ml-0.5">{{ sortDir === 'asc' ? '↑' : '↓' }}</span>
          </th>
          <th
            v-if="isVisible('modified')"
            class="text-left py-2.5 px-4 font-medium text-gray-500 cursor-pointer select-none hover:text-gray-700 transition-colors"
            @click="toggleSort('modified')"
          >
            Modified
            <span v-if="sortBy === 'modified'" class="text-indigo-500 ml-0.5">{{ sortDir === 'asc' ? '↑' : '↓' }}</span>
          </th>
          <th
            v-if="isVisible('date')"
            class="text-left py-2.5 px-4 font-medium text-gray-500 cursor-pointer select-none hover:text-gray-700 transition-colors"
            @click="toggleSort('date')"
          >
            Published
            <span v-if="sortBy === 'date'" class="text-indigo-500 ml-0.5">{{ sortDir === 'asc' ? '↑' : '↓' }}</span>
          </th>
          <th v-if="isVisible('status')" class="text-left py-2.5 px-4 font-medium text-gray-500">Status</th>
          <th v-if="isVisible('tags')" class="text-left py-2.5 px-4 font-medium text-gray-500">Tags</th>
          <th class="w-12">
            <!-- Column visibility dropdown -->
            <div class="relative">
              <button
                class="text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-100 transition-colors"
                title="Toggle columns"
                @click.stop="columnMenuOpen = !columnMenuOpen"
              >
                <div class="i-carbon-column text-sm"></div>
              </button>
              <div
                v-if="columnMenuOpen"
                class="absolute right-0 top-full mt-1 bg-white rounded-lg shadow-lg border border-gray-200 py-1 z-50 min-w-36"
                @click.stop
              >
                <label
                  v-for="col in COLUMNS"
                  :key="col.key"
                  class="flex items-center gap-2 px-3 py-1.5 text-xs text-gray-600 hover:bg-gray-50 cursor-pointer select-none"
                  :class="col.key === 'title' ? 'opacity-50 cursor-not-allowed' : ''"
                >
                  <input
                    type="checkbox"
                    :checked="isVisible(col.key)"
                    :disabled="col.key === 'title'"
                    class="accent-indigo-500"
                    @change="toggleColumn(col.key)"
                  >
                  {{ col.label }}
                </label>
              </div>
            </div>
          </th>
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
          <td v-if="isVisible('location')" class="py-2.5 px-4">
            <div class="font-mono text-xs text-gray-500">{{ post.space }}/{{ post.category }}</div>
            <Badge
              v-if="spaceTypeMap?.[post.space] && spaceTypeMap[post.space] !== 'blog'"
              :variant="spaceTypeMap[post.space]"
              size="xs"
              class="mt-0.5"
            >{{ spaceTypeMap[post.space] }}</Badge>
          </td>
          <td v-if="isVisible('modified')" class="py-2.5 px-4 text-gray-500">
            {{ post.modified && post.modified > 0 ? formatDate(new Date(post.modified).toISOString().slice(0, 10)) : '—' }}
          </td>
          <td v-if="isVisible('date')" class="py-2.5 px-4 text-gray-500">
            {{ post.draft ? '—' : formatDate(post.date) }}
          </td>
          <td v-if="isVisible('status')" class="py-2.5 px-4">
            <div class="flex items-center gap-1 flex-wrap">
              <Badge
                :variant="post.draft ? 'draft' : post.publish_at && new Date(post.publish_at) > new Date() ? 'scheduled' : 'published'"
              >{{ post.draft ? 'Draft' : post.publish_at && new Date(post.publish_at) > new Date() ? 'Scheduled' : 'Published' }}</Badge>
              <Badge v-if="post.sticky" variant="pinned" size="xs" title="Pinned">Pinned</Badge>
              <Badge v-if="post.visibility === 'unlisted'" variant="unlisted" size="xs" title="Unlisted">Unlisted</Badge>
              <span v-if="post.license" class="inline-flex items-center gap-0.5 text-[10px] text-gray-400" :title="post.license">
                <div class="i-carbon-license text-[10px]"></div>
                {{ licenseName(post.license) }}
              </span>
            </div>
          </td>
          <td v-if="isVisible('tags')" class="py-2.5 px-4">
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
