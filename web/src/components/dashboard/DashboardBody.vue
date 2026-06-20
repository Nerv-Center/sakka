<script setup lang="ts">
/**
 * Shared dashboard body — stat cards + (admin) storage widget + recent posts.
 * Extracted from DashboardPage so the admin dashboard and the scope-primary
 * house Home render one implementation. Presentational: the parent loads the
 * data and handles navigation.
 */
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { PostEntry, SpaceInfo, StatsResponse } from '@/api/types'
import StatCard from '@/components/ui/StatCard.vue'
import StorageWidget from '@/components/ui/StorageWidget.vue'
import Badge from '@/components/ui/Badge.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import { useLocale } from '@/composables/useLocale'

const props = defineProps<{
  posts: PostEntry[]
  spaces: SpaceInfo[]
  stats: StatsResponse | null
  loading: boolean
  /** Show the storage widget — gate to admins (it reads admin-only /admin/stats). */
  showStorage?: boolean
  /** Show the "View all" link in the recent-posts header. */
  showViewAll?: boolean
}>()
const emit = defineEmits<{ open: [post: PostEntry]; viewAll: [] }>()
const { formatDate } = useLocale()
const { t } = useI18n()

const totalPosts = computed(() => props.posts.length)
const publishedCount = computed(() => props.posts.filter(p => !p.draft).length)
const draftCount = computed(() => props.posts.filter(p => p.draft).length)
const spaceCount = computed(() => props.spaces.length)
const recentPosts = computed(() => props.posts.slice(0, 5))
</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('dashboard.dashboardBody.loading')" />
  <template v-else>
    <!-- Stats -->
    <div class="grid grid-cols-2 sm:grid-cols-4 gap-3 sm:gap-4 mb-6 sm:mb-8">
      <StatCard :label="t('dashboard.dashboardBody.totalPosts')" :value="totalPosts" />
      <StatCard :label="t('dashboard.dashboardBody.published')" :value="publishedCount" value-class="text-emerald-600" />
      <StatCard :label="t('dashboard.dashboardBody.drafts')" :value="draftCount" value-class="text-amber-600" />
      <StatCard :label="t('dashboard.dashboardBody.spaces')" :value="spaceCount" />
    </div>

    <!-- Storage (admins only) -->
    <StorageWidget
      v-if="showStorage && stats"
      :stats="stats"
      size="md"
      storage-key="sakka-dash-storage"
      class="mb-6 sm:mb-8 max-w-xl"
    />

    <!-- Recent posts -->
    <div class="bg-admin-surface rounded-lg border border-admin-border">
      <div class="px-4 sm:px-5 py-3 sm:py-4 border-b border-admin-border flex items-center">
        <h2 class="text-sm font-semibold text-admin-fg">{{ t('dashboard.dashboardBody.recentPosts') }}</h2>
        <div class="flex-1"></div>
        <button
          v-if="showViewAll"
          class="text-sm text-admin-accent hover:text-admin-accent bg-transparent border-none cursor-pointer"
          @click="emit('viewAll')"
        >
          {{ t('dashboard.dashboardBody.viewAll') }}
        </button>
      </div>
      <div v-if="recentPosts.length === 0" class="px-5 py-8 text-sm text-admin-muted text-center">
        {{ t('dashboard.dashboardBody.noPostsYet') }}
      </div>
      <div v-else>
        <div
          v-for="post in recentPosts"
          :key="`${post.space}/${post.category}/${post.slug}`"
          class="flex items-center gap-3 px-4 sm:px-5 py-3 border-b border-admin-border last:border-b-0 hover:bg-admin-accent-soft cursor-pointer transition-colors"
          @click="emit('open', post)"
        >
          <div class="flex-1 min-w-0">
            <div class="text-sm font-medium text-admin-fg truncate">{{ post.title }}</div>
            <div class="text-xs text-admin-muted">{{ post.space }}/{{ post.category }}</div>
          </div>
          <Badge :variant="post.draft ? 'draft' : 'published'" class="shrink-0 hidden sm:inline-flex">
            {{ post.draft ? t('dashboard.dashboardBody.draft') : t('dashboard.dashboardBody.published') }}
          </Badge>
          <div class="text-xs text-admin-muted shrink-0 hidden sm:block">{{ formatDate(post.date) }}</div>
        </div>
      </div>
    </div>
  </template>
</template>
