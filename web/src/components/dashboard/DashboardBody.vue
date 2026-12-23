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
import { useUiDates } from '@/composables/useUiDates'
import { usePublicationClock } from '@/composables/usePublicationClock'
import { useScheduleBlockedLabel } from '@/composables/useScheduleBlockedLabel'
import { postStatus, statusVariant, storedPublishAt, type PostState } from '@/utils/post-status'
import EmptyState from '@/components/ui/EmptyState.vue'

const props = defineProps<{
  posts: PostEntry[]
  /** How many posts have a blocked schedule, null when that is not known. `posts` can hold fewer of them. */
  blockedCount: number | null
  spaces: SpaceInfo[]
  stats: StatsResponse | null
  loading: boolean
  /** Show the storage widget — gate to admins (it reads admin-only /admin/stats). */
  showStorage?: boolean
  /** Show the "View all" link in the recent-posts header. */
  showViewAll?: boolean
}>()
const emit = defineEmits<{ open: [post: PostEntry]; viewAll: [] }>()
const { date: formatDate } = useUiDates()
const { t } = useI18n()
const scheduleBlockedLabel = useScheduleBlockedLabel()

const publicationNow = usePublicationClock(() => props.posts)
const totalPosts = computed(() => props.posts.length)
const statusLabels = computed<Record<PostState, string>>(() => ({
  published: t('dashboard.dashboardBody.published'),
  scheduled: t('dashboard.dashboardBody.scheduled'),
  draft: t('dashboard.dashboardBody.draft'),
  invalidPublishAt: t('dashboard.dashboardBody.invalidPublishAt'),
  scheduleBlocked: scheduleBlockedLabel(),
}))
/** The post's state when this page knows it. A post in any other state counts in the total only and shows no badge. */
function knownState(post: PostEntry): PostState | undefined {
  const state = postStatus(post, publicationNow.value)
  return Object.hasOwn(statusLabels.value, state) ? state : undefined
}
const statusCounts = computed(() => {
  const counts: Record<PostState, number> = { published: 0, scheduled: 0, draft: 0, invalidPublishAt: 0, scheduleBlocked: 0 }
  for (const post of props.posts) {
    const state = knownState(post)
    if (state) counts[state]++
  }
  return counts
})
function statusTitle(post: PostEntry): string | undefined {
  return knownState(post) === 'invalidPublishAt' ? t('content.postTable.storedValue', { value: storedPublishAt(post) ?? '' }) : undefined
}
/** Five cards always show; an invalid publish time and a blocked schedule add one each while there are any. */
const cardColumns = computed(() => ['lg:grid-cols-5', 'lg:grid-cols-6', 'lg:grid-cols-7'][Number(statusCounts.value.invalidPublishAt > 0) + Number(props.blockedCount !== null && props.blockedCount > 0)])
const spaceCount = computed(() => props.spaces.length)
const recentPosts = computed(() => props.posts.slice(0, 5))
</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('dashboard.dashboardBody.loading')" />
  <template v-else>
    <!-- Stats -->
    <div class="grid grid-cols-2 sm:grid-cols-3 gap-3 sm:gap-4 mb-6 sm:mb-8" :class="cardColumns">
      <StatCard :label="t('dashboard.dashboardBody.totalPosts')" :value="totalPosts" />
      <StatCard :label="t('dashboard.dashboardBody.published')" :value="statusCounts.published" value-class="text-admin-success-text" />
      <StatCard :label="t('dashboard.dashboardBody.scheduled')" :value="statusCounts.scheduled" value-class="text-admin-accent" />
      <StatCard :label="t('dashboard.dashboardBody.drafts')" :value="statusCounts.draft" value-class="text-admin-warning-text" />
      <StatCard v-if="statusCounts.invalidPublishAt > 0" :label="t('dashboard.dashboardBody.invalidPublishAt')" :value="statusCounts.invalidPublishAt" value-class="text-admin-warning-text" />
      <StatCard v-if="blockedCount !== null && blockedCount > 0" :label="scheduleBlockedLabel()" :value="blockedCount" value-class="text-admin-warning-text" />
      <StatCard :label="t('dashboard.dashboardBody.spaces')" :value="spaceCount" />
    </div>

    <!-- Recent posts, with Storage in a side column for admins -->
    <div class="dash-row">
      <div class="dash-split" :class="{ 'dash-split--storage': showStorage && stats }">
        <div class="bg-admin-surface rounded-lg border border-admin-border min-w-0" data-testid="dashboard-recent-posts">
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
          <EmptyState v-if="recentPosts.length === 0" compact>{{ t('dashboard.dashboardBody.noPostsYet') }}</EmptyState>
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
              <Badge v-if="knownState(post)" dot :variant="statusVariant(knownState(post)!)" :title="statusTitle(post)" class="shrink-0 hidden sm:inline-flex">
                {{ statusLabels[knownState(post)!] }}
              </Badge>
              <div class="text-xs text-admin-muted shrink-0 hidden sm:block">{{ formatDate(post.date) }}</div>
            </div>
          </div>
        </div>
        <StorageWidget
          v-if="showStorage && stats"
          :stats="stats"
          size="md"
          storage-key="sakka-dash-storage"
          data-testid="dashboard-storage"
        />
      </div>
    </div>
  </template>
</template>

<style scoped>
/* Recent posts take the remaining width and Storage a 380 px column once
   the content area is 900 px wide; narrower, they stack, posts first. */
.dash-row { container-type: inline-size; }
.dash-split { display: grid; grid-template-columns: minmax(0, 1fr); gap: 1.5rem; align-items: start; }
@container (min-width: 900px) {
  .dash-split--storage { grid-template-columns: minmax(0, 1fr) 380px; }
}
</style>
