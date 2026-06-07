<script setup lang="ts">
import { ref, computed } from 'vue'
import { useRouter } from 'vue-router'
import { listAllPosts, listSpaces } from '@/api/client'
import type { PostEntry, SpaceInfo } from '@/api/types'
import PageHeader from '@/components/ui/PageHeader.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import Badge from '@/components/ui/Badge.vue'
import NewPostModal from '@/components/ui/NewPostModal.vue'
import { useAuth } from '@/composables/useAuth'
import { usePageLoad } from '@/composables/usePageLoad'
import { useLocale } from '@/composables/useLocale'
import { getWritableSpaceSlugs } from '@/composables/useSpaceRole'

const { user, isAdmin } = useAuth()
const { formatRelative } = useLocale()
const router = useRouter()

const posts = ref<PostEntry[]>([])
const spaces = ref<SpaceInfo[]>([])
const writableSlugs = ref<Set<string>>(new Set())
const error = ref('')
const showNewPost = ref(false)

const { loading } = usePageLoad(async () => {
  const [p, s] = await Promise.all([listAllPosts(), listSpaces()])
  posts.value = p
  spaces.value = s
  // Admins skip the per-space lookup — they can always write.
  if (!isAdmin.value) {
    writableSlugs.value = await getWritableSpaceSlugs(s.map(sp => sp.slug))
  }
}, error)

// Hide the "Write a new post" button when the user has no write role on any
// space — clicking it would only land them in a modal full of unsavable
// targets. Admins always see it.
const canWriteAnywhere = computed(() =>
  isAdmin.value || writableSlugs.value.size > 0,
)

// Filter to the current user's posts only (drafts + published they authored).
// Backend doesn't currently expose author on PostEntry directly, so for MVP
// we show all posts the user can see — that's still a strict subset for
// non-admin roles because of RBAC.
const myPosts = computed(() => posts.value
  .slice()
  .sort((a, b) => (b.modified ?? 0) - (a.modified ?? 0))
)

const drafts = computed(() => myPosts.value.filter(p => p.draft))
const published = computed(() => myPosts.value.filter(p => !p.draft))

function openPost(p: PostEntry) {
  router.push(`/write/${p.space}/${p.category}/${p.slug}`)
}

function newPost() {
  showNewPost.value = true
}

function handleNewPostConfirm(space: string, category: string) {
  showNewPost.value = false
  router.push(`/write/${space}/${category}`)
}
</script>

<template>
  <PageHeader :title="user?.display_name || user?.username || 'Your posts'" />

  <div class="flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading" text="Loading your posts..." />
    <ErrorBanner v-else-if="error" :message="error" @dismiss="error = ''" />

    <div v-else class="max-w-3xl mx-auto">
      <!-- New post button — only shown when the user can write in at least one space -->
      <button
        v-if="canWriteAnywhere"
        class="w-full flex items-center justify-center gap-2 py-4 mb-6 rounded-lg bg-admin-accent text-admin-accent-fg text-sm font-medium border-none cursor-pointer hover:opacity-90 transition-opacity"
        @click="newPost"
      >
        <div class="i-carbon-add text-lg"></div>
        Write a new post
      </button>

      <!-- Drafts -->
      <section v-if="drafts.length" class="mb-6">
        <h2 class="text-xs font-semibold text-gray-400 uppercase tracking-wider mb-3">Drafts</h2>
        <div class="bg-white rounded-lg border border-gray-200 divide-y divide-gray-100">
          <button
            v-for="p in drafts"
            :key="`${p.space}/${p.category}/${p.slug}`"
            class="w-full flex items-center gap-3 px-4 py-3 bg-transparent border-none cursor-pointer hover:bg-gray-50 transition-colors text-left"
            @click="openPost(p)"
          >
            <Badge variant="draft" size="xs">Draft</Badge>
            <div class="flex-1 min-w-0">
              <div class="text-sm text-gray-900 truncate">{{ p.title || '(untitled)' }}</div>
              <div class="text-xs text-gray-400 font-mono">{{ p.space }}/{{ p.category }}</div>
            </div>
            <div v-if="p.modified" class="text-xs text-gray-400">{{ formatRelative(new Date(p.modified * 1000).toISOString()) }}</div>
          </button>
        </div>
      </section>

      <!-- Published -->
      <section v-if="published.length">
        <h2 class="text-xs font-semibold text-gray-400 uppercase tracking-wider mb-3">Recent posts</h2>
        <div class="bg-white rounded-lg border border-gray-200 divide-y divide-gray-100">
          <button
            v-for="p in published"
            :key="`${p.space}/${p.category}/${p.slug}`"
            class="w-full flex items-center gap-3 px-4 py-3 bg-transparent border-none cursor-pointer hover:bg-gray-50 transition-colors text-left"
            @click="openPost(p)"
          >
            <div class="flex-1 min-w-0">
              <div class="text-sm text-gray-900 truncate">{{ p.title }}</div>
              <div class="text-xs text-gray-400 font-mono">{{ p.space }}/{{ p.category }}</div>
            </div>
            <div v-if="p.modified" class="text-xs text-gray-400">{{ formatRelative(new Date(p.modified * 1000).toISOString()) }}</div>
          </button>
        </div>
      </section>

      <EmptyState v-if="!drafts.length && !published.length" icon="i-carbon-document-blank">
        No posts yet. Click "Write a new post" to get started.
      </EmptyState>
    </div>
  </div>

  <NewPostModal
    v-if="showNewPost"
    @confirm="handleNewPostConfirm"
    @close="showNewPost = false"
  />
</template>
