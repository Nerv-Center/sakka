<script setup lang="ts">
/**
 * Space overview — the per-space landing. Counts + your role + recent posts,
 * scoped to one space. (Not done yet: the Media stat, once per-space media
 * for contributors is resolved.)
 */
import { ref, computed, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { listSpacePosts } from '@/api/client'
import type { PostEntry, SpaceInfo } from '@/api/types'
import { useUiDates } from '@/composables/useUiDates'
import { useRoleLabel } from '@/composables/useRoleLabel'
import { usePublicationClock } from '@/composables/usePublicationClock'
import { useScheduleBlockedLabel } from '@/composables/useScheduleBlockedLabel'
import { isDraft, postStatus, statusVariant, storedPublishAt, type PostState } from '@/utils/post-status'
import PageHeader from '@/components/ui/PageHeader.vue'
import StatCard from '@/components/ui/StatCard.vue'
import Badge from '@/components/ui/Badge.vue'
import NewPostModal from '@/components/ui/NewPostModal.vue'
import EmptyState from '@/components/ui/EmptyState.vue'

const props = defineProps<{ space: SpaceInfo; role: string | null; canWrite: boolean }>()
const emit = defineEmits<{ openTab: [id: string] }>()

const router = useRouter()
const { date: formatDate } = useUiDates()
const { t } = useI18n()
const roleLabel = useRoleLabel()
const scheduleBlockedLabel = useScheduleBlockedLabel()

const posts = ref<PostEntry[]>([])
const loading = ref(true)
async function load() {
  loading.value = true
  try { posts.value = await listSpacePosts(props.space.slug) }
  finally { loading.value = false }
}
onMounted(load)

const publicationNow = usePublicationClock(() => posts.value)
const statusLabels = computed<Record<PostState, string>>(() => ({
  draft: t('kanri.panels.overviewPanel.draft'),
  scheduled: t('content.postTable.statusScheduled'),
  published: t('kanri.panels.overviewPanel.published'),
  invalidPublishAt: t('content.postTable.statusInvalidPublishAt'),
  scheduleBlocked: scheduleBlockedLabel(),
}))
const statusOf = (post: PostEntry) => postStatus(post, publicationNow.value)
const statusTitle = (post: PostEntry) => statusOf(post) === 'invalidPublishAt'
  ? t('content.postTable.storedValue', { value: storedPublishAt(post) ?? '' })
  : undefined

const postCount = computed(() => posts.value.length)
const draftCount = computed(() => posts.value.filter(p => isDraft(p, publicationNow.value)).length)
const recent = computed(() => posts.value.slice(0, 6))

const showNewPost = ref(false)
function openPost(p: PostEntry) { router.push(`/write/${p.space}/${p.category}/${p.slug}`) }
function handleNewPostConfirm(space: string, category: string) {
  showNewPost.value = false
  router.push(`/write/${space}/${category}`)
}
</script>

<template>
  <div>
    <PageHeader :title="t('kanri.panels.overviewPanel.crumb')">
      <template v-if="canWrite" #actions>
        <button type="button" class="btn-primary flex items-center gap-1.5 shrink-0 whitespace-nowrap" @click="showNewPost = true">
          <div class="i-carbon-add text-sm" aria-hidden="true" />
          {{ t('kanri.panels.overviewPanel.newPost') }}
        </button>
      </template>
    </PageHeader>
    <div class="ov">
      <div class="stats">
        <StatCard :label="t('kanri.panels.overviewPanel.statPosts')" :value="postCount" />
        <StatCard :label="t('kanri.panels.overviewPanel.statDrafts')" :value="draftCount" value-class="text-admin-warning-text" />
        <StatCard :label="t('kanri.panels.overviewPanel.statYourRole')" :value="role ? roleLabel(role) : '—'" value-class="text-admin-fg !text-xl" />
      </div>

      <section class="recent">
        <div class="recent-head">
          <div class="col-label">{{ t('kanri.panels.overviewPanel.recentLabel') }}</div>
          <button class="viewall" @click="emit('openTab', 'posts')">{{ t('kanri.panels.overviewPanel.viewAllPosts') }}</button>
        </div>
        <div v-if="loading" class="muted">{{ t('kanri.panels.overviewPanel.loading') }}</div>
        <EmptyState v-else-if="!recent.length" compact>{{ t('kanri.panels.overviewPanel.noPosts') }}</EmptyState>
        <button
          v-for="p in recent" :key="`${p.category}/${p.slug}`"
          class="row" @click="openPost(p)"
        >
          <span class="row-main">
            <span class="row-title">{{ p.title || p.slug }}</span>
            <span class="row-sub">{{ p.category }}, {{ formatDate(p.date) }}</span>
          </span>
          <Badge dot :variant="statusVariant(statusOf(p))" :title="statusTitle(p)" class="shrink-0">{{ statusLabels[statusOf(p)] }}</Badge>
        </button>
      </section>

      <NewPostModal
        v-if="showNewPost"
        :initial-space="space.slug"
        @confirm="handleNewPostConfirm"
        @close="showNewPost = false"
      />
    </div>
  </div>
</template>

<style scoped>
.ov { padding: 28px 32px; max-width: 1000px; }
.stats { display: grid; grid-template-columns: repeat(3, 1fr); gap: 14px; margin-bottom: 26px; }
.recent-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 10px; }
.col-label {
  font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 10px;
  letter-spacing: .18em; text-transform: uppercase; color: var(--admin-muted);
}
.viewall { background: none; border: none; cursor: pointer; color: var(--admin-accent); font-size: 12px; }
.muted { color: var(--admin-muted); font-size: 13px; padding: 6px 2px; }
.row {
  width: 100%; display: flex; align-items: center; gap: 12px; text-align: left;
  background: var(--admin-surface); border: 1px solid var(--admin-border); border-radius: 8px;
  padding: 10px 12px; margin-bottom: 8px; cursor: pointer;
}
.row:hover { border-color: var(--admin-accent); }
.row-main { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
.row-title { font-size: 14px; color: var(--admin-fg); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.row-sub { font-size: 12px; color: var(--admin-muted); }
@media (max-width: 820px) { .stats { grid-template-columns: repeat(3, 1fr); } }
</style>
