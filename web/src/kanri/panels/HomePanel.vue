<script setup lang="ts">
/**
 * House (global) home — the cross-space landing. A merge: the rich existing
 * dashboard surface (DashboardBody: stats + recent + admin storage) wrapped
 * with the hybrid pointers — a heading and the "your spaces" server-list.
 * Storage is gated to admins (it reads admin-only /admin/stats); the rest
 * derives from readable-scoped lists, so this works for any contributor.
 */
import { ref, computed, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { listSpaces, getStats } from '@/api/client'
import { countBlockedPosts, listEveryReadablePost } from '@/api/post-lists'
import type { PostEntry, SpaceInfo, StatsResponse } from '@/api/types'
import { useAuth } from '@/composables/useAuth'
import DashboardBody from '@/components/dashboard/DashboardBody.vue'
import NewPostModal from '@/components/ui/NewPostModal.vue'
import EmptyState from '@/components/ui/EmptyState.vue'

const emit = defineEmits<{ openSpace: [slug: string] }>()
const router = useRouter()
const { user } = useAuth()
const { t } = useI18n()

const posts = ref<PostEntry[]>([])
const postsFailed = ref(false)
/** Null while the count is not known, also when only the count failed. */
const blockedCount = ref<number | null>(null)
const spaces = ref<SpaceInfo[]>([])
const stats = ref<StatsResponse | null>(null)
const loading = ref(true)
const isAdmin = computed(() => user.value?.role === 'admin')

onMounted(async () => {
  try {
    const [postList, blocked, spaceList] = await Promise.allSettled([
      listEveryReadablePost(), countBlockedPosts(), listSpaces(),
    ])
    if (spaceList.status === 'rejected') throw spaceList.reason
    spaces.value = spaceList.value
    if (postList.status === 'rejected') {
      postsFailed.value = true
      throw postList.reason
    }
    posts.value = postList.value
    blockedCount.value = blocked.status === 'fulfilled' ? blocked.value : null
    if (isAdmin.value) stats.value = await getStats().catch(() => null)
  } finally {
    loading.value = false
  }
})

const postsBySpace = computed(() => {
  const m: Record<string, number> = {}
  for (const p of posts.value) m[p.space] = (m[p.space] || 0) + 1
  return m
})

const showNewPost = ref(false)
function openPost(p: PostEntry) { router.push(`/write/${p.space}/${p.category}/${p.slug}`) }
function handleNewPostConfirm(space: string, category: string) {
  showNewPost.value = false
  router.push(`/write/${space}/${category}`)
}
</script>

<template>
  <div class="home">
    <div class="home-head">
      <h2 class="greeting">{{ t('kanri.panels.homePanel.title') }}</h2>
      <button class="np" @click="showNewPost = true"><span class="i-carbon-add"></span> {{ t('kanri.panels.homePanel.newPost') }}</button>
    </div>

    <!-- pointer: your spaces -->
    <section class="spaces-strip">
      <div class="col-label">{{ t('kanri.panels.homePanel.yourSpaces') }}</div>
      <EmptyState v-if="!loading && !spaces.length" compact>{{ t('kanri.panels.homePanel.noSpaces') }}</EmptyState>
      <div v-else class="space-cards">
        <button
          v-for="s in spaces" :key="s.slug"
          class="space-card" :data-testid="`home-space-${s.slug}`"
          @click="emit('openSpace', s.slug)"
        >
          <span class="sc-glyph">{{ (s.name || s.slug).charAt(0).toUpperCase() }}</span>
          <span class="sc-text">
            <span class="sc-name">{{ s.name }}</span>
            <span v-if="!postsFailed" class="sc-sub">{{ t('kanri.panels.homePanel.postCount', { n: postsBySpace[s.slug] || 0 }) }}</span>
          </span>
        </button>
      </div>
    </section>

    <!-- merged: the shared dashboard surface -->
    <DashboardBody
      v-if="!postsFailed"
      :posts="posts"
      :blocked-count="blockedCount"
      :spaces="spaces"
      :stats="stats"
      :loading="loading"
      :show-storage="isAdmin"
      @open="openPost"
    />

    <NewPostModal v-if="showNewPost" @confirm="handleNewPostConfirm" @close="showNewPost = false" />
  </div>
</template>

<style scoped>
.home { padding: 28px; max-width: 1100px; }
.home-head { display: flex; align-items: flex-start; justify-content: space-between; margin-bottom: 22px; gap: 16px; }
.greeting { font-size: 24px; font-weight: 600; letter-spacing: -0.01em; margin: 0; color: var(--admin-fg); }
.greeting .quiet { font-weight: 400; font-style: italic; color: var(--admin-muted); }
.np {
  display: inline-flex; align-items: center; gap: 6px; flex-shrink: 0;
  background: var(--admin-accent); color: #fff; border: none; border-radius: 999px;
  padding: 8px 16px; cursor: pointer; font-size: 12px; font-weight: 500;
}
.np:hover { filter: brightness(1.06); }
.spaces-strip { margin-bottom: 26px; }
.col-label {
  font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 10px;
  letter-spacing: .18em; text-transform: uppercase; color: var(--admin-muted); margin-bottom: 10px;
}
.space-cards { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 10px; }
.space-card {
  display: flex; align-items: center; gap: 10px; text-align: left;
  background: var(--admin-surface); border: 1px solid var(--admin-border);
  border-radius: 10px; padding: 10px 12px; cursor: pointer;
}
.space-card:hover { border-color: var(--admin-accent); }
.sc-glyph {
  width: 34px; height: 34px; border-radius: 8px; flex-shrink: 0;
  background: var(--admin-accent-soft); border: 1px solid var(--admin-border);
  color: var(--admin-accent-text); font-weight: 600;
  display: flex; align-items: center; justify-content: center; font-size: 15px;
}
.sc-text { display: flex; flex-direction: column; min-width: 0; }
.sc-name { font-size: 14px; color: var(--admin-fg); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sc-sub { font-size: 11px; color: var(--admin-muted); }
</style>
