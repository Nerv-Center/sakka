<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { listAllPosts, listSpaces } from '../api/client'
import type { PostEntry, SpaceInfo } from '../api/types'
import PageHeader from '../components/ui/PageHeader.vue'
import ErrorBanner from '../components/ui/ErrorBanner.vue'

const router = useRouter()

const posts = ref<PostEntry[]>([])
const spaces = ref<SpaceInfo[]>([])
const loading = ref(true)
const error = ref('')

// Filters
const search = ref('')
const filterSpace = ref('')
const filterStatus = ref('')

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

const filteredPosts = computed(() => {
  return posts.value.filter(post => {
    if (search.value) {
      const q = search.value.toLowerCase()
      if (!post.title.toLowerCase().includes(q)) return false
    }
    if (filterSpace.value && post.space !== filterSpace.value) return false
    if (filterStatus.value === 'published' && post.draft) return false
    if (filterStatus.value === 'draft' && !post.draft) return false
    return true
  })
})

const uniqueSpaces = computed(() => {
  const set = new Set(posts.value.map(p => p.space))
  return [...set].sort()
})

function openPost(post: PostEntry) {
  router.push(`/editor/${post.space}/${post.category}/${post.slug}`)
}

function newPost() {
  router.push('/editor')
}
</script>

<template>
  <PageHeader title="Posts" :count="`${posts.length} posts`">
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
    <div class="flex items-center gap-3 mb-5">
      <input
        v-model="search"
        type="text"
        placeholder="Search posts..."
        class="input-base w-56"
      >
      <select v-model="filterSpace" class="input-base w-auto">
        <option value="">All spaces</option>
        <option v-for="sb in uniqueSpaces" :key="sb" :value="sb">{{ sb }}</option>
      </select>
      <select v-model="filterStatus" class="input-base w-auto">
        <option value="">All status</option>
        <option value="published">Published</option>
        <option value="draft">Draft</option>
      </select>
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
            <th class="text-left py-2.5 px-4 font-medium text-gray-500 w-[40%]">Title</th>
            <th class="text-left py-2.5 px-4 font-medium text-gray-500">Location</th>
            <th class="text-left py-2.5 px-4 font-medium text-gray-500">Date</th>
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
          >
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
            <td class="py-2.5 px-4 text-gray-500">{{ post.date }}</td>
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
                <span
                  v-for="tag in post.tags"
                  :key="tag"
                  class="inline-block px-1.5 py-0.5 rounded text-xs bg-gray-100 text-gray-600"
                >
                  {{ tag }}
                </span>
              </div>
            </td>
            <td class="py-2.5 px-4 text-right">
              <button
                class="text-gray-400 hover:text-gray-700 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-gray-100 transition-colors"
                @click="openPost(post)"
                title="Edit"
              >
                <div class="i-carbon-edit text-sm"></div>
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
  </div>
</template>
