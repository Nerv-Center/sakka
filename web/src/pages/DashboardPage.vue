<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { listAllPosts, listSubblogs } from '../api/client'
import type { PostEntry, SubblogInfo } from '../api/types'

const router = useRouter()

const posts = ref<PostEntry[]>([])
const subblogs = ref<SubblogInfo[]>([])
const loading = ref(true)

onMounted(async () => {
  try {
    const [p, s] = await Promise.all([listAllPosts(), listSubblogs()])
    posts.value = p
    subblogs.value = s
  } finally {
    loading.value = false
  }
})

const totalPosts = computed(() => posts.value.length)
const publishedCount = computed(() => posts.value.filter(p => !p.draft).length)
const draftCount = computed(() => posts.value.filter(p => p.draft).length)
const subblogCount = computed(() => subblogs.value.length)

const recentPosts = computed(() => posts.value.slice(0, 5))

function openPost(post: PostEntry) {
  router.push(`/editor/${post.subblog}/${post.category}/${post.slug}`)
}
</script>

<template>
  <div class="px-8 py-5 bg-white border-b border-gray-200 flex items-center gap-4 shrink-0">
    <h1 class="text-xl font-semibold text-gray-900">Dashboard</h1>
    <div class="flex-1"></div>
    <button
      class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors flex items-center gap-1.5"
      @click="router.push('/editor')"
    >
      <div class="i-carbon-add text-base"></div>
      New Post
    </button>
  </div>

  <div class="flex-1 overflow-y-auto p-8">
    <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">Loading...</div>

    <template v-else>
      <!-- Stats -->
      <div class="grid grid-cols-4 gap-4 mb-8">
        <div class="bg-white rounded-lg border border-gray-200 p-5">
          <div class="text-sm text-gray-500 mb-1">Total Posts</div>
          <div class="text-2xl font-semibold text-gray-900">{{ totalPosts }}</div>
        </div>
        <div class="bg-white rounded-lg border border-gray-200 p-5">
          <div class="text-sm text-gray-500 mb-1">Published</div>
          <div class="text-2xl font-semibold text-emerald-600">{{ publishedCount }}</div>
        </div>
        <div class="bg-white rounded-lg border border-gray-200 p-5">
          <div class="text-sm text-gray-500 mb-1">Drafts</div>
          <div class="text-2xl font-semibold text-amber-600">{{ draftCount }}</div>
        </div>
        <div class="bg-white rounded-lg border border-gray-200 p-5">
          <div class="text-sm text-gray-500 mb-1">Subblogs</div>
          <div class="text-2xl font-semibold text-gray-900">{{ subblogCount }}</div>
        </div>
      </div>

      <!-- Recent posts -->
      <div class="bg-white rounded-lg border border-gray-200">
        <div class="px-5 py-4 border-b border-gray-200 flex items-center">
          <h2 class="text-sm font-semibold text-gray-900">Recent Posts</h2>
          <div class="flex-1"></div>
          <button
            class="text-sm text-indigo-500 hover:text-indigo-700 bg-transparent border-none cursor-pointer"
            @click="router.push('/content')"
          >
            View all
          </button>
        </div>
        <div v-if="recentPosts.length === 0" class="px-5 py-8 text-sm text-gray-400 text-center">
          No posts yet.
        </div>
        <div v-else>
          <div
            v-for="post in recentPosts"
            :key="`${post.subblog}/${post.category}/${post.slug}`"
            class="flex items-center gap-3 px-5 py-3 border-b border-gray-100 last:border-b-0 hover:bg-gray-50 cursor-pointer transition-colors"
            @click="openPost(post)"
          >
            <div class="flex-1 min-w-0">
              <div class="text-sm font-medium text-gray-900 truncate">{{ post.title }}</div>
              <div class="text-xs text-gray-400">{{ post.subblog }}/{{ post.category }}</div>
            </div>
            <span
              class="inline-block px-2 py-0.5 rounded-full text-xs font-medium shrink-0"
              :class="post.draft
                ? 'bg-amber-50 text-amber-700'
                : 'bg-emerald-50 text-emerald-700'"
            >
              {{ post.draft ? 'Draft' : 'Published' }}
            </span>
            <div class="text-xs text-gray-400 shrink-0">{{ post.date }}</div>
          </div>
        </div>
      </div>
    </template>
  </div>
</template>
