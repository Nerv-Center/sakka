<script setup lang="ts">
/**
 * Space "Write" tab — a launchpad into the editor (which is its own room).
 * Start a new post, continue a draft, or reopen a recent one; each routes to
 * the existing /write editor. Keeps the tab metaphor (a panel in the shell)
 * while delegating the actual writing to the real editor.
 */
import { ref, computed, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { listSpacePosts } from '@/api/client'
import type { SpaceInfo, PostEntry } from '@/api/types'
import { useUiDates } from '@/composables/useUiDates'
import { postStatus } from '@/utils/post-status'
import NewPostModal from '@/components/ui/NewPostModal.vue'
import EmptyState from '@/components/ui/EmptyState.vue'

const props = defineProps<{ space: SpaceInfo }>()

const { t } = useI18n()
const router = useRouter()
const { date: formatDate } = useUiDates()

const posts = ref<PostEntry[]>([])
const loading = ref(true)
// The per-space management list (own drafts + readable content), scoped
// server-side — the public feed hid drafts, so "Continue a draft" was empty.
async function load() {
  loading.value = true
  try { posts.value = await listSpacePosts(props.space.slug) }
  finally { loading.value = false }
}
onMounted(load)

// A published post with a saved change is still published; the server's state says so where `draft` does not.
const drafts = computed(() => posts.value.filter(p => postStatus(p) === 'draft'))
const recent = computed(() => posts.value.filter(p => postStatus(p) !== 'draft').slice(0, 5))

const showNewPost = ref(false)
function openPost(p: PostEntry) { router.push(`/write/${p.space}/${p.category}/${p.slug}`) }
function handleNewPostConfirm(space: string, category: string) {
  showNewPost.value = false
  router.push(`/write/${space}/${category}`)
}
</script>

<template>
  <div class="write">
    <div class="hero">
      <div>
        <div class="crumb">{{ space.slug }} <span class="sep">/</span> {{ t('kanri.panels.writePanel.crumbWrite') }}</div>
        <h2 class="title">{{ t('kanri.panels.writePanel.startWriting', { name: space.name }) }}</h2>
      </div>
      <button class="np" data-testid="kanri-write-new" @click="showNewPost = true">
        <span class="i-carbon-pen"></span> {{ t('kanri.panels.writePanel.newPost') }}
      </button>
    </div>

    <section v-if="drafts.length" class="block">
      <div class="col-label">{{ t('kanri.panels.writePanel.continueADraft') }}</div>
      <button v-for="p in drafts" :key="`d-${p.category}/${p.slug}`" class="row" @click="openPost(p)">
        <span class="row-main">
          <span class="row-title">{{ p.title || p.slug }}</span>
          <span class="row-sub">{{ p.category }}, {{ formatDate(p.date) }}</span>
        </span>
        <span class="draft-tag">{{ t('kanri.panels.writePanel.draftTag') }}</span>
      </button>
    </section>

    <section class="block">
      <div class="col-label">{{ t('kanri.panels.writePanel.recentlyPublished') }}</div>
      <div v-if="loading" class="muted">{{ t('kanri.panels.writePanel.loading') }}</div>
      <EmptyState v-else-if="!recent.length" compact>{{ t('kanri.panels.writePanel.nothingPublishedYet') }}</EmptyState>
      <button v-for="p in recent" :key="`r-${p.category}/${p.slug}`" class="row" @click="openPost(p)">
        <span class="row-main">
          <span class="row-title">{{ p.title || p.slug }}</span>
          <span class="row-sub">{{ p.category }}, {{ formatDate(p.date) }}</span>
        </span>
        <span class="i-carbon-edit row-edit"></span>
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
.write { padding: 28px; max-width: 820px; }
.hero { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; margin-bottom: 24px; }
.crumb {
  font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 10px;
  letter-spacing: .12em; text-transform: uppercase; color: var(--admin-accent);
}
.crumb .sep { opacity: .4; margin: 0 5px; }
.title { font-size: 22px; font-weight: 600; letter-spacing: -0.01em; margin: 6px 0 0; color: var(--admin-fg); }
.np {
  display: inline-flex; align-items: center; gap: 6px; flex-shrink: 0;
  background: var(--admin-accent); color: var(--admin-accent-fg); border: none; border-radius: 999px;
  padding: 9px 18px; cursor: pointer; font-size: 13px; font-weight: 500;
}
.np:hover { filter: brightness(1.06); }
.block { margin-bottom: 22px; }
.col-label {
  font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 10px;
  letter-spacing: .18em; text-transform: uppercase; color: var(--admin-muted); margin-bottom: 10px;
}
.muted { color: var(--admin-muted); font-size: 13px; }
.row {
  width: 100%; display: flex; align-items: center; gap: 12px; text-align: left;
  background: var(--admin-surface); border: 1px solid var(--admin-border); border-radius: 8px;
  padding: 11px 13px; margin-bottom: 8px; cursor: pointer;
}
.row:hover { border-color: var(--admin-accent); }
.row-main { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
.row-title { font-size: 14px; color: var(--admin-fg); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.row-sub { font-size: 12px; color: var(--admin-muted); }
.draft-tag {
  font-size: 9px; letter-spacing: .1em; text-transform: uppercase; color: var(--admin-warning-text);
  border: 1px solid var(--admin-border); border-radius: 999px; padding: 2px 9px; flex-shrink: 0;
}
.row-edit { color: var(--admin-muted); flex-shrink: 0; }
</style>
