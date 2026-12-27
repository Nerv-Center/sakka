<script setup lang="ts">
import { ref } from 'vue'
import { useRouter } from 'vue-router'
import { listSpaces, getStats } from '@/api/client'
import { countBlockedPosts, listEveryReadablePost } from '@/api/post-lists'
import type { PostEntry, SpaceInfo, StatsResponse } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import NewPostModal from '@/components/ui/NewPostModal.vue'
import DashboardBody from '@/components/dashboard/DashboardBody.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()

const router = useRouter()

const posts = ref<PostEntry[]>([])
/** Null while the count is not known, also when only the count failed. */
const blockedCount = ref<number | null>(null)
const spaces = ref<SpaceInfo[]>([])
const stats = ref<StatsResponse | null>(null)

const { loading } = usePageLoad(async () => {
  const [p, blocked, s, st] = await Promise.all([listEveryReadablePost(), countBlockedPosts().catch(() => null), listSpaces(), getStats()])
  posts.value = p
  blockedCount.value = blocked
  spaces.value = s
  stats.value = st
})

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
  <PageHeader :title="t('pages.dashboardPage.title')">
    <template #actions>
      <button
        class="btn-primary flex items-center gap-1.5"
        @click="showNewPost = true"
      >
        <div class="i-carbon-add text-base"></div>
        {{ t('pages.dashboardPage.newPost') }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-4 sm:p-8">
    <DashboardBody
      :posts="posts"
      :blocked-count="blockedCount"
      :spaces="spaces"
      :stats="stats"
      :loading="loading"
      :show-storage="true"
      show-view-all
      @open="openPost"
      @view-all="router.push('/posts')"
    />
  </div>

  <NewPostModal
    v-if="showNewPost"
    @confirm="handleNewPostConfirm"
    @close="showNewPost = false"
  />
</template>
