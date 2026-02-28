<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { listAllPosts, listSpaces, deletePost, movePost } from '../api/client'
import type { PostEntry, SpaceInfo } from '../api/types'
import PageHeader from '../components/ui/PageHeader.vue'
import ErrorBanner from '../components/ui/ErrorBanner.vue'
import ConfirmModal from '../components/ui/ConfirmModal.vue'
import MoveModal from '../components/ui/MoveModal.vue'
import TagFilterModal from '../components/TagFilterModal.vue'
import { useLocale } from '../composables/useLocale'

const { formatDate } = useLocale()
import SearchSelect from '../components/SearchSelect.vue'

const router = useRouter()

const posts = ref<PostEntry[]>([])
const spaces = ref<SpaceInfo[]>([])
const loading = ref(true)
const error = ref('')

// Filters
const search = ref('')
const filterSpace = ref('')
const filterCategory = ref('')
const filterStatus = ref<'' | 'published' | 'draft'>('')
const includeTags = ref<string[]>([])
const excludeTags = ref<string[]>([])
const showTagFilter = ref(false)

// Sort
const sortBy = ref<'date' | 'title' | 'location'>('date')
const sortDir = ref<'asc' | 'desc'>('desc')

onMounted(async () => {
  try {
    const [p, s] = await Promise.all([listAllPosts(), listSpaces()])
    posts.value = p
    spaces.value = s
  } catch (e: any) {
    error.value = e.message || 'Failed to load posts'
  } finally {
    loading.value = false
  }
})

// Reset category when space changes
watch(filterSpace, () => {
  filterCategory.value = ''
})

const uniqueSpaces = computed(() => {
  const set = new Set(posts.value.map(p => p.space))
  return [...set].sort()
})

const uniqueCategories = computed(() => {
  if (!filterSpace.value) return []
  const set = new Set(
    posts.value
      .filter(p => p.space === filterSpace.value)
      .map(p => p.category)
  )
  return [...set].sort()
})

const uniqueTags = computed(() => {
  const counts = new Map<string, number>()
  for (const post of posts.value) {
    for (const tag of post.tags) {
      counts.set(tag, (counts.get(tag) || 0) + 1)
    }
  }
  return [...counts.entries()]
    .sort((a, b) => a[0].localeCompare(b[0]))
    .map(([name, count]) => ({ name, count }))
})

const spaceOptions = computed(() => [
  { name: 'All spaces', slug: '' },
  ...uniqueSpaces.value.map(s => ({ name: s, slug: s })),
])

const categoryOptions = computed(() => [
  { name: 'All categories', slug: '' },
  ...uniqueCategories.value.map(c => ({ name: c, slug: c })),
])

const statusOptions = [
  { name: 'All status', slug: '' },
  { name: 'Published', slug: 'published' },
  { name: 'Draft', slug: 'draft' },
]

const hasActiveFilters = computed(() =>
  search.value || filterSpace.value || filterCategory.value || filterStatus.value
  || includeTags.value.length > 0 || excludeTags.value.length > 0
)

const tagFilterCount = computed(() =>
  includeTags.value.length + excludeTags.value.length
)

const filteredPosts = computed(() => {
  let result = posts.value.filter(post => {
    if (search.value) {
      const q = search.value.toLowerCase()
      const matches = post.title.toLowerCase().includes(q)
        || post.slug.toLowerCase().includes(q)
        || post.tags.some(t => t.toLowerCase().includes(q))
        || (post.summary?.toLowerCase().includes(q) ?? false)
        || post.space.toLowerCase().includes(q)
        || post.category.toLowerCase().includes(q)
      if (!matches) return false
    }
    if (filterSpace.value && post.space !== filterSpace.value) return false
    if (filterCategory.value && post.category !== filterCategory.value) return false
    if (filterStatus.value === 'published' && post.draft) return false
    if (filterStatus.value === 'draft' && !post.draft) return false
    if (includeTags.value.length > 0 && !post.tags.some(t => includeTags.value.includes(t))) return false
    if (excludeTags.value.length > 0 && post.tags.some(t => excludeTags.value.includes(t))) return false
    return true
  })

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

const headerCount = computed(() => {
  if (hasActiveFilters.value) {
    return `${filteredPosts.value.length} of ${posts.value.length} posts`
  }
  return `${posts.value.length} posts`
})

function toggleSort(col: 'date' | 'title' | 'location') {
  if (sortBy.value === col) {
    sortDir.value = sortDir.value === 'asc' ? 'desc' : 'asc'
  } else {
    sortBy.value = col
    sortDir.value = col === 'title' || col === 'location' ? 'asc' : 'desc'
  }
}

function clearFilter(key: 'search' | 'space' | 'category' | 'status') {
  if (key === 'search') search.value = ''
  else if (key === 'space') { filterSpace.value = ''; filterCategory.value = '' }
  else if (key === 'category') filterCategory.value = ''
  else if (key === 'status') filterStatus.value = ''
}

function removeIncludeTag(tag: string) {
  includeTags.value = includeTags.value.filter(t => t !== tag)
}

function removeExcludeTag(tag: string) {
  excludeTags.value = excludeTags.value.filter(t => t !== tag)
}

function clearAllFilters() {
  search.value = ''
  filterSpace.value = ''
  filterCategory.value = ''
  filterStatus.value = ''
  includeTags.value = []
  excludeTags.value = []
}

function toggleIncludeTag(tag: string) {
  if (includeTags.value.includes(tag)) {
    includeTags.value = includeTags.value.filter(t => t !== tag)
  } else {
    // Remove from excludes if present, add to includes
    excludeTags.value = excludeTags.value.filter(t => t !== tag)
    includeTags.value = [...includeTags.value, tag]
  }
}

function openPost(post: PostEntry) {
  router.push(`/editor/${post.space}/${post.category}/${post.slug}`)
}

function newPost() {
  router.push('/editor')
}

// --- Selection & Delete ---
function postKey(p: PostEntry) {
  return `${p.space}/${p.category}/${p.slug}`
}

const selected = ref(new Set<string>())
const allSelected = computed(() =>
  filteredPosts.value.length > 0 && filteredPosts.value.every(p => selected.value.has(postKey(p)))
)

function toggleSelectAll() {
  if (allSelected.value) {
    selected.value = new Set()
  } else {
    selected.value = new Set(filteredPosts.value.map(postKey))
  }
}

function toggleSelect(post: PostEntry) {
  const key = postKey(post)
  const next = new Set(selected.value)
  if (next.has(key)) next.delete(key)
  else next.add(key)
  selected.value = next
}

const confirmDelete = ref<PostEntry[] | null>(null)
const deleting = ref(false)

function askDeleteOne(post: PostEntry) {
  confirmDelete.value = [post]
}

function askDeleteSelected() {
  const toDelete = filteredPosts.value.filter(p => selected.value.has(postKey(p)))
  if (toDelete.length > 0) confirmDelete.value = toDelete
}

async function executeDelete() {
  if (!confirmDelete.value) return
  deleting.value = true
  try {
    for (const p of confirmDelete.value) {
      await deletePost(p.space, p.category, p.slug)
    }
    const deletedKeys = new Set(confirmDelete.value.map(postKey))
    posts.value = posts.value.filter(p => !deletedKeys.has(postKey(p)))
    selected.value = new Set([...selected.value].filter(k => !deletedKeys.has(k)))
    confirmDelete.value = null
  } catch (e: any) {
    error.value = e.message || 'Delete failed'
  } finally {
    deleting.value = false
  }
}

// --- Move ---
const movingPosts = ref<PostEntry[] | null>(null)
const moveLoading = ref(false)

function askMoveOne(post: PostEntry) {
  movingPosts.value = [post]
}

function askMoveSelected() {
  const toMove = filteredPosts.value.filter(p => selected.value.has(postKey(p)))
  if (toMove.length > 0) movingPosts.value = toMove
}

async function executeMove(targetSpace: string, targetCategory: string) {
  if (!movingPosts.value) return
  moveLoading.value = true
  try {
    for (const p of movingPosts.value) {
      await movePost(p.space, p.category, p.slug, {
        target_space: targetSpace,
        target_category: targetCategory,
      })
    }
    // Refresh post list to reflect new locations
    const movedKeys = new Set(movingPosts.value.map(postKey))
    for (const p of posts.value) {
      if (movedKeys.has(postKey(p))) {
        p.space = targetSpace
        p.category = targetCategory
      }
    }
    selected.value = new Set()
    movingPosts.value = null
  } catch (e: any) {
    error.value = e.message || 'Move failed'
  } finally {
    moveLoading.value = false
  }
}
</script>

<template>
  <PageHeader title="Posts" :count="headerCount">
    <template #actions>
      <button
        class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors flex items-center gap-1.5"
        @click="newPost"
      >
        <div class="i-carbon-add text-base"></div>
        New Post
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <!-- Error -->
    <ErrorBanner v-if="error" :message="error" :dismissible="false" />

    <!-- Filters -->
    <div class="flex items-center gap-3 mb-3">
      <div class="relative flex-1 max-w-xs">
        <div class="i-carbon-search absolute left-2.5 top-1/2 -translate-y-1/2 text-gray-400 text-sm pointer-events-none"></div>
        <input
          v-model="search"
          type="text"
          placeholder="Search title, tags, slug..."
          class="input-base w-full pl-8"
        >
      </div>
      <SearchSelect v-model="filterSpace" :options="spaceOptions" placeholder="All spaces" />
      <SearchSelect v-model="filterCategory" :options="categoryOptions" placeholder="All categories" :disabled="!filterSpace" />
      <button
        class="input-base w-auto flex items-center gap-1.5 cursor-pointer"
        @click="showTagFilter = true"
      >
        Tags{{ tagFilterCount > 0 ? ` (${tagFilterCount})` : '' }}
        <div class="i-carbon-filter text-xs text-gray-400"></div>
      </button>
      <SearchSelect v-model="filterStatus" :options="statusOptions" placeholder="All status" />
    </div>

    <!-- Active filter pills -->
    <div v-if="hasActiveFilters" class="flex items-center gap-2 mb-4 flex-wrap">
      <span
        v-if="search"
        class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-gray-100 text-gray-700"
      >
        search: {{ search }}
        <button class="text-gray-400 hover:text-gray-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none" @click="clearFilter('search')">&times;</button>
      </span>
      <span
        v-if="filterSpace"
        class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-indigo-50 text-indigo-700"
      >
        space: {{ filterSpace }}
        <button class="text-indigo-400 hover:text-indigo-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none" @click="clearFilter('space')">&times;</button>
      </span>
      <span
        v-if="filterCategory"
        class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-indigo-50 text-indigo-700"
      >
        category: {{ filterCategory }}
        <button class="text-indigo-400 hover:text-indigo-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none" @click="clearFilter('category')">&times;</button>
      </span>
      <span
        v-for="tag in includeTags"
        :key="'inc-' + tag"
        class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-teal-50 text-teal-700"
      >
        +{{ tag }}
        <button class="text-teal-400 hover:text-teal-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none" @click="removeIncludeTag(tag)">&times;</button>
      </span>
      <span
        v-for="tag in excludeTags"
        :key="'exc-' + tag"
        class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs bg-red-50 text-red-700"
      >
        -{{ tag }}
        <button class="text-red-400 hover:text-red-700 bg-transparent border-none cursor-pointer p-0 text-xs leading-none" @click="removeExcludeTag(tag)">&times;</button>
      </span>
      <span
        v-if="filterStatus"
        class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs"
        :class="filterStatus === 'draft' ? 'bg-amber-50 text-amber-700' : 'bg-emerald-50 text-emerald-700'"
      >
        {{ filterStatus }}
        <button
          class="bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
          :class="filterStatus === 'draft' ? 'text-amber-400 hover:text-amber-700' : 'text-emerald-400 hover:text-emerald-700'"
          @click="clearFilter('status')"
        >&times;</button>
      </span>
      <button
        class="text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer underline"
        @click="clearAllFilters"
      >
        Clear all
      </button>
    </div>

    <!-- Bulk action bar -->
    <div
      v-if="selected.size > 0"
      class="flex items-center gap-3 mb-3 px-3 py-2 bg-indigo-50 rounded-md border border-indigo-200"
    >
      <span class="text-sm text-indigo-700 font-medium">{{ selected.size }} selected</span>
      <button
        class="px-2.5 py-1 text-xs rounded-md bg-indigo-500 text-white hover:bg-indigo-600 cursor-pointer transition-colors border-none flex items-center gap-1"
        @click="askMoveSelected"
      >
        <div class="i-carbon-move text-xs"></div>
        Move
      </button>
      <button
        class="px-2.5 py-1 text-xs rounded-md bg-red-500 text-white hover:bg-red-600 cursor-pointer transition-colors border-none flex items-center gap-1"
        @click="askDeleteSelected"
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

    <!-- Loading -->
    <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">
      Loading posts...
    </div>

    <!-- Empty -->
    <div v-else-if="filteredPosts.length === 0 && !error" class="text-sm text-gray-400 py-12 text-center">
      <template v-if="posts.length === 0">
        No posts yet. Create your first one!
      </template>
      <template v-else>
        No posts match your filters.
      </template>
    </div>

    <!-- Table -->
    <div v-else class="bg-white rounded-lg border border-gray-200 overflow-hidden">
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
          <tr
            v-for="post in filteredPosts"
            :key="`${post.space}/${post.category}/${post.slug}`"
            class="border-b border-gray-100 hover:bg-gray-50 transition-colors"
            :class="selected.has(postKey(post)) ? 'bg-indigo-50/50' : ''"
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
                @click="openPost(post)"
              >
                {{ post.title }}
              </button>
              <div v-if="post.summary" class="text-xs text-gray-400 mt-0.5 truncate max-w-80">
                {{ post.summary }}
              </div>
            </td>
            <td class="py-2.5 px-4 font-mono text-xs text-gray-500">
              {{ post.space }}/{{ post.category }}
            </td>
            <td class="py-2.5 px-4 text-gray-500">{{ formatDate(post.date) }}</td>
            <td class="py-2.5 px-4">
              <span
                class="inline-block px-2 py-0.5 rounded-full text-xs font-medium"
                :class="post.draft
                  ? 'bg-amber-50 text-amber-700'
                  : 'bg-emerald-50 text-emerald-700'"
              >
                {{ post.draft ? 'Draft' : 'Published' }}
              </span>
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
                  @click="toggleIncludeTag(tag)"
                >
                  {{ tag }}
                </button>
              </div>
            </td>
            <td class="py-2.5 px-4 text-right">
              <div class="flex items-center justify-end gap-0.5">
                <button
                  class="text-gray-400 hover:text-gray-700 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-100 transition-colors"
                  @click="openPost(post)"
                  title="Edit"
                >
                  <div class="i-carbon-edit text-sm"></div>
                </button>
                <button
                  class="text-gray-400 hover:text-indigo-500 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-indigo-50 transition-colors"
                  @click.stop="askMoveOne(post)"
                  title="Move"
                >
                  <div class="i-carbon-move text-sm"></div>
                </button>
                <button
                  class="text-gray-400 hover:text-red-500 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-red-50 transition-colors"
                  @click.stop="askDeleteOne(post)"
                  title="Move to Trash"
                >
                  <div class="i-carbon-trash-can text-sm"></div>
                </button>
              </div>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </div>

  <!-- Tag filter modal -->
  <TagFilterModal
    v-if="showTagFilter"
    :all-tags="uniqueTags"
    v-model:include-tags="includeTags"
    v-model:exclude-tags="excludeTags"
    @close="showTagFilter = false"
  />

  <!-- Delete confirmation modal -->
  <ConfirmModal
    v-if="confirmDelete"
    :title="confirmDelete.length === 1 ? 'Move to Trash' : `Trash ${confirmDelete.length} posts`"
    :message="confirmDelete.length === 1
      ? `Move '${confirmDelete[0].title}' to trash? You can restore it later.`
      : `Move ${confirmDelete.length} posts to trash? You can restore them later.`"
    confirm-label="Move to Trash"
    :loading="deleting"
    @confirm="executeDelete"
    @close="confirmDelete = null"
  />

  <!-- Move modal -->
  <MoveModal
    v-if="movingPosts"
    :posts="movingPosts"
    :loading="moveLoading"
    @confirm="executeMove"
    @close="movingPosts = null"
  />
</template>
