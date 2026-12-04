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
import { postStatus, statusVariant, storedPublishAt, type PostState } from '@/utils/post-status'
import StatCard from '@/components/ui/StatCard.vue'
import Badge from '@/components/ui/Badge.vue'
import NewPostModal from '@/components/ui/NewPostModal.vue'

const props = defineProps<{ space: SpaceInfo; role: string | null; canWrite: boolean }>()
const emit = defineEmits<{ openTab: [id: string] }>()

const router = useRouter()
const { date: formatDate } = useUiDates()
const { t } = useI18n()
const roleLabel = useRoleLabel()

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
}))
const statusOf = (post: PostEntry) => postStatus(post, publicationNow.value)
const statusTitle = (post: PostEntry) => statusOf(post) === 'invalidPublishAt'
  ? t('content.postTable.storedValue', { value: storedPublishAt(post) ?? '' })
  : undefined

const postCount = computed(() => posts.value.length)
const draftCount = computed(() => posts.value.filter(p => statusOf(p) === 'draft').length)
const recent = computed(() => posts.value.slice(0, 6))

const showNewPost = ref(false)
function openPost(p: PostEntry) { router.push(`/write/${p.space}/${p.category}/${p.slug}`) }
function handleNewPostConfirm(space: string, category: string) {
  showNewPost.value = false
  router.push(`/write/${space}/${category}`)
}
</script>

<template>
  <div class="ov">
    <div class="ov-head">
      <div class="ov-crumb">{{ space.slug }} <span class="sep">/</span> {{ t('kanri.panels.overviewPanel.crumb') }}</div>
      <h2 class="ov-title">{{ space.name }}</h2>
      <p v-if="space.description" class="ov-sub">{{ space.description }}</p>
    </div>
    <div class="ov-actions" v-if="canWrite">
      <button class="np" @click="showNewPost = true"><span class="i-carbon-add"></span> {{ t('kanri.panels.overviewPanel.newPost') }}</button>
    </div>

    <div class="stats">
      <StatCard :label="t('kanri.panels.overviewPanel.statPosts')" :value="postCount" />
      <StatCard :label="t('kanri.panels.overviewPanel.statDrafts')" :value="draftCount" value-class="text-amber-600" />
      <StatCard :label="t('kanri.panels.overviewPanel.statYourRole')" :value="role ? roleLabel(role) : '—'" value-class="text-admin-fg !text-xl" />
    </div>

    <section class="recent">
      <div class="recent-head">
        <div class="col-label">{{ t('kanri.panels.overviewPanel.recentLabel') }}</div>
        <button class="viewall" @click="emit('openTab', 'posts')">{{ t('kanri.panels.overviewPanel.viewAllPosts') }}</button>
      </div>
      <div v-if="loading" class="muted">{{ t('kanri.panels.overviewPanel.loading') }}</div>
      <div v-else-if="!recent.length" class="muted">{{ t('kanri.panels.overviewPanel.noPosts') }}</div>
      <button
        v-for="p in recent" :key="`${p.category}/${p.slug}`"
        class="row" @click="openPost(p)"
      >
        <span class="row-main">
          <span class="row-title">{{ p.title || p.slug }}</span>
          <span class="row-sub">{{ p.category }}, {{ formatDate(p.date) }}</span>
        </span>
        <Badge :variant="statusVariant(statusOf(p))" :title="statusTitle(p)" class="shrink-0">{{ statusLabels[statusOf(p)] }}</Badge>
      </button>
    </section>

    <NewPostModal
      v-if="showNewPost"
      :initial-space="space.slug"
      @confirm="handleNewPostConfirm"
      @close="showNewPost = false"
    />
  </div>
</template>

<style scoped>
.ov { padding: 28px; max-width: 1000px; position: relative; }
.ov-head { margin-bottom: 20px; }
.ov-crumb {
  font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 10px;
  letter-spacing: .12em; text-transform: uppercase; color: var(--admin-accent);
}
.ov-crumb .sep { opacity: .4; margin: 0 5px; }
.ov-title { font-size: 24px; font-weight: 600; letter-spacing: -0.01em; margin: 6px 0 0; color: var(--admin-fg); }
.ov-sub { font-size: 13px; color: var(--admin-muted); margin: 4px 0 0; max-width: 60ch; }
.ov-actions { position: absolute; top: 28px; right: 28px; }
.np {
  display: inline-flex; align-items: center; gap: 6px;
  background: var(--admin-accent); color: #fff; border: none; border-radius: 999px;
  padding: 8px 16px; cursor: pointer; font-size: 12px; font-weight: 500;
}
.np:hover { filter: brightness(1.06); }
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
