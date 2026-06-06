<script setup lang="ts">
/**
 * Space overview — the per-space landing. Counts + your role + recent posts,
 * scoped to one space. (The Media stat joins in slice 3 once per-space media
 * for contributors is resolved.)
 */
import { ref, computed, onMounted, watch } from 'vue'
import { useRouter } from 'vue-router'
import { listAllPosts } from '@/api/client'
import type { PostEntry, SpaceInfo } from '@/api/types'
import { useLocale } from '@/composables/useLocale'
import StatCard from '@/components/ui/StatCard.vue'
import Badge from '@/components/ui/Badge.vue'
import NewPostModal from '@/components/ui/NewPostModal.vue'

const props = defineProps<{ space: SpaceInfo; role: string | null; canWrite: boolean }>()
const emit = defineEmits<{ openTab: [id: string] }>()

const router = useRouter()
const { formatDate } = useLocale()

const allPosts = ref<PostEntry[]>([])
const loading = ref(true)
async function load() {
  loading.value = true
  try { allPosts.value = await listAllPosts() }
  finally { loading.value = false }
}
onMounted(load)
// Reload-free: the list is cross-space; just refilter when the space changes.
watch(() => props.space.slug, () => { /* spacePosts recomputes */ })

const spacePosts = computed(() => allPosts.value.filter(p => p.space === props.space.slug))
const postCount = computed(() => spacePosts.value.length)
const draftCount = computed(() => spacePosts.value.filter(p => p.draft).length)
const recent = computed(() => spacePosts.value.slice(0, 6))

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
      <div class="ov-crumb">{{ space.slug }} <span class="sep">/</span> overview</div>
      <h2 class="ov-title">{{ space.name }}</h2>
      <p v-if="space.description" class="ov-sub">{{ space.description }}</p>
    </div>
    <div class="ov-actions" v-if="canWrite">
      <button class="np" @click="showNewPost = true"><span class="i-carbon-add"></span> New post</button>
    </div>

    <div class="stats">
      <StatCard label="Posts" :value="postCount" />
      <StatCard label="Drafts" :value="draftCount" value-class="text-amber-600" />
      <StatCard label="Your role" :value="role || '—'" value-class="capitalize text-gray-900 !text-xl" />
    </div>

    <section class="recent">
      <div class="recent-head">
        <div class="col-label">Recent</div>
        <button class="viewall" @click="emit('openTab', 'posts')">View all posts</button>
      </div>
      <div v-if="loading" class="muted">Loading…</div>
      <div v-else-if="!recent.length" class="muted">No posts in this space yet.</div>
      <button
        v-for="p in recent" :key="`${p.category}/${p.slug}`"
        class="row" @click="openPost(p)"
      >
        <span class="row-main">
          <span class="row-title">{{ p.title || p.slug }}</span>
          <span class="row-sub">{{ p.category }} · {{ formatDate(p.date) }}</span>
        </span>
        <Badge :variant="p.draft ? 'draft' : 'published'" class="shrink-0">{{ p.draft ? 'Draft' : 'Published' }}</Badge>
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
