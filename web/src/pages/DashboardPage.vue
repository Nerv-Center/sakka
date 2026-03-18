<script setup lang="ts">
import { ref, computed } from 'vue'
import { useRouter } from 'vue-router'
import { listAllPosts, listSpaces, getStats } from '@/api/client'
import type { PostEntry, SpaceInfo, StatsResponse } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import NewPostModal from '@/components/ui/NewPostModal.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import StatCard from '@/components/ui/StatCard.vue'
import StorageWidget from '@/components/ui/StorageWidget.vue'
import Badge from '@/components/ui/Badge.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import { useLocale } from '@/composables/useLocale'

const { formatDate } = useLocale()
const router = useRouter()

const posts = ref<PostEntry[]>([])
const spaces = ref<SpaceInfo[]>([])
const stats = ref<StatsResponse | null>(null)

const { loading } = usePageLoad(async () => {
  const [p, s, st] = await Promise.all([listAllPosts(), listSpaces(), getStats()])
  posts.value = p
  spaces.value = s
  stats.value = st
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

  <div class="flex-1 overflow-y-auto p-4 sm:p-8">
    <LoadingPlaceholder v-if="loading" text="Loading..." />

    <template v-else>
      <!-- Stats -->
      <div class="grid grid-cols-2 sm:grid-cols-4 gap-3 sm:gap-4 mb-6 sm:mb-8">
        <StatCard label="Total Posts" :value="totalPosts" />
        <StatCard label="Published" :value="publishedCount" value-class="text-emerald-600" />
        <StatCard label="Drafts" :value="draftCount" value-class="text-amber-600" />
        <StatCard label="Spaces" :value="spaceCount" />
      </div>

      <!-- Storage -->
      <StorageWidget
        v-if="stats"
        :stats="stats"
        size="md"
        storage-key="sakka-dash-storage"
        class="mb-6 sm:mb-8 max-w-xl"
      />

      <!-- Recent posts -->
      <div class="bg-white rounded-lg border border-gray-200">
        <div class="px-4 sm:px-5 py-3 sm:py-4 border-b border-gray-200 flex items-center">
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
            class="flex items-center gap-3 px-4 sm:px-5 py-3 border-b border-gray-100 last:border-b-0 hover:bg-gray-50 cursor-pointer transition-colors"
            @click="openPost(post)"
          >
            <div class="flex-1 min-w-0">
              <div class="text-sm font-medium text-gray-900 truncate">{{ post.title }}</div>
              <div class="text-xs text-gray-400">{{ post.space }}/{{ post.category }}</div>
            </div>
            <Badge :variant="post.draft ? 'draft' : 'published'" class="shrink-0 hidden sm:inline-flex">
              {{ post.draft ? 'Draft' : 'Published' }}
            </Badge>
            <div class="text-xs text-gray-400 shrink-0 hidden sm:block">{{ formatDate(post.date) }}</div>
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
