<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { listAllPosts, listSpaces } from '../api/client'
import type { PostEntry, SpaceInfo } from '../api/types'
import PageHeader from '../components/ui/PageHeader.vue'
import SectionCard from '../components/ui/SectionCard.vue'
import NewPostModal from '../components/ui/NewPostModal.vue'
import { useLocale } from '../composables/useLocale'

const { formatDate } = useLocale()

const router = useRouter()

const posts = ref<PostEntry[]>([])
const spaces = ref<SpaceInfo[]>([])
const loading = ref(true)

onMounted(async () => {
  try {
    const [p, s] = await Promise.all([listAllPosts(), listSpaces()])
    posts.value = p
    spaces.value = s
  } finally {
    loading.value = false
  }
})

const totalPosts = computed(() => posts.value.length)
const publishedCount = computed(() => posts.value.filter(p => !p.draft).length)
const draftCount = computed(() => posts.value.filter(p => p.draft).length)
const spaceCount = computed(() => spaces.value.length)

const recentPosts = computed(() => posts.value.slice(0, 5))

const showNewPost = ref(false)

function openPost(post: PostEntry) {
  router.push(`/editor/${post.space}/${post.category}/${post.slug}`)
}

function handleNewPostConfirm(space: string, category: string) {
  showNewPost.value = false
  router.push(`/editor/${space}/${category}`)
}
</script>

<template>
  <PageHeader title="Dashboard">
    <template #actions>
      <button
        class="btn-primary flex items-center gap-1.5"
        @click="showNewPost = true"
      >
        <div class="i-carbon-add text-base"></div>
        New Post
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">Loading...</div>

    <template v-else>
      <!-- Stats -->
      <div class="grid grid-cols-4 gap-4 mb-8">
        <SectionCard>
          <div class="text-sm text-gray-500 mb-1">Total Posts</div>
          <div class="text-2xl font-semibold text-gray-900">{{ totalPosts }}</div>
        </SectionCard>
        <SectionCard>
          <div class="text-sm text-gray-500 mb-1">Published</div>
          <div class="text-2xl font-semibold text-emerald-600">{{ publishedCount }}</div>
        </SectionCard>
        <SectionCard>
          <div class="text-sm text-gray-500 mb-1">Drafts</div>
          <div class="text-2xl font-semibold text-amber-600">{{ draftCount }}</div>
        </SectionCard>
        <SectionCard>
          <div class="text-sm text-gray-500 mb-1">Spaces</div>
          <div class="text-2xl font-semibold text-gray-900">{{ spaceCount }}</div>
        </SectionCard>
      </div>

      <!-- Recent posts -->
      <div class="bg-white rounded-lg border border-gray-200">
        <div class="px-5 py-4 border-b border-gray-200 flex items-center">
          <h2 class="text-sm font-semibold text-gray-900">Recent Posts</h2>
          <div class="flex-1"></div>
          <button
            class="text-sm text-indigo-500 hover:text-indigo-700 bg-transparent border-none cursor-pointer"
            @click="router.push('/posts')"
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
            :key="`${post.space}/${post.category}/${post.slug}`"
            class="flex items-center gap-3 px-5 py-3 border-b border-gray-100 last:border-b-0 hover:bg-gray-50 cursor-pointer transition-colors"
            @click="openPost(post)"
          >
            <div class="flex-1 min-w-0">
              <div class="text-sm font-medium text-gray-900 truncate">{{ post.title }}</div>
              <div class="text-xs text-gray-400">{{ post.space }}/{{ post.category }}</div>
            </div>
            <span
              class="inline-block px-2 py-0.5 rounded-full text-xs font-medium shrink-0"
              :class="post.draft
                ? 'bg-amber-50 text-amber-700'
                : 'bg-emerald-50 text-emerald-700'"
            >
              {{ post.draft ? 'Draft' : 'Published' }}
            </span>
            <div class="text-xs text-gray-400 shrink-0">{{ formatDate(post.date) }}</div>
          </div>
        </div>
      </div>
    </template>
  </div>

  <NewPostModal
    v-if="showNewPost"
    @confirm="handleNewPostConfirm"
    @close="showNewPost = false"
  />
</template>
