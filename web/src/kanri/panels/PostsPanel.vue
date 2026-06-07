<script setup lang="ts">
/**
 * Scope-aware posts list (decision P). One component drives both the house
 * "All posts" view (scope = null → every readable post, with a space filter)
 * and a space's Posts tab (scope = that space → locked to it). Reuses the
 * shipped PostTable / NotesList list surfaces + the same open/delete/move/
 * quick-edit handlers as ContentPage, so behaviour stays in one shape; the
 * slice-4 cut-over points /admin/posts at this same surface.
 */
import { ref, computed, onMounted, watch } from 'vue'
import { useRouter } from 'vue-router'
import { listReadablePosts, listSpacePosts, listTags, deletePost, movePost, updatePost } from '@/api/client'
import type { PostEntry, TagInfo, SpaceInfo, UpdatePost } from '@/api/types'
import { useConfirmAction } from '@/composables/useConfirmAction'
import PostTable from '@/components/content/PostTable.vue'
import NotesList from '@/components/content/NotesList.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import MoveModal from '@/components/ui/MoveModal.vue'
import NewPostModal from '@/components/ui/NewPostModal.vue'
import { toErrorMessage } from '@/utils/error'

const props = defineProps<{ scope: SpaceInfo | null; canWrite: boolean }>()

const router = useRouter()

const posts = ref<PostEntry[]>([])
const allTags = ref<TagInfo[]>([])
const loading = ref(true)
const error = ref('')

async function load() {
  loading.value = true
  error.value = ''
  try {
    // Space scope → the RBAC-scoped per-space list. House scope (null) → the
    // cross-space readable list (own drafts + readable spaces' content).
    const loadPosts = props.scope ? listSpacePosts(props.scope.slug) : listReadablePosts()
    const [p, t] = await Promise.all([loadPosts, listTags()])
    posts.value = p
    allTags.value = t
  } catch (e) {
    error.value = toErrorMessage(e, 'Failed to load posts')
  } finally {
    loading.value = false
  }
}
onMounted(load)
// Reload when the active space changes (the list is scoped server-side; this
// panel instance may be reused across /s/<a>/posts → /s/<b>/posts).
watch(() => props.scope?.slug, load)

const search = ref('')
const filterSpace = ref('') // only used in the house (scope = null) view

const scopeSlug = computed(() => props.scope?.slug ?? null)
const isWiki = computed(() => props.scope?.space_type === 'wiki')
const isNotes = computed(() => props.scope?.space_type === 'notes')

// space type per slug — for the house view PostTable needs it to label rows
const uniqueSpaces = computed(() => [...new Set(posts.value.map(p => p.space))].sort())
const spaceTypeMap = computed<Record<string, string>>(() =>
  props.scope ? { [props.scope.slug]: props.scope.space_type } : {})

const filteredPosts = computed(() => posts.value.filter(p => {
  if (scopeSlug.value) { if (p.space !== scopeSlug.value) return false }
  else if (filterSpace.value && p.space !== filterSpace.value) return false
  if (search.value) {
    const q = search.value.toLowerCase()
    if (!(p.title.toLowerCase().includes(q)
      || p.slug.toLowerCase().includes(q)
      || p.space.toLowerCase().includes(q)
      || p.category.toLowerCase().includes(q)
      || p.tags.some(t => t.toLowerCase().includes(q)))) return false
  }
  return true
}))

function openPost(p: PostEntry) { router.push(`/write/${p.space}/${p.category}/${p.slug}`) }

const showNewPost = ref(false)
function handleNewPostConfirm(space: string, category: string) {
  showNewPost.value = false
  router.push(`/write/${space}/${category}`)
}

// --- delete / move / quick-edit (same shape as ContentPage) ---
const postKey = (p: PostEntry) => `${p.space}/${p.category}/${p.slug}`
const deleteAction = useConfirmAction<PostEntry[]>()
async function executeDelete() {
  await deleteAction.execute(async (items) => {
    try {
      for (const p of items) await deletePost(p.space, p.category, p.slug)
      const gone = new Set(items.map(postKey))
      posts.value = posts.value.filter(p => !gone.has(postKey(p)))
    } catch (e) { error.value = toErrorMessage(e, 'Delete failed'); throw e }
  })
}

const movingPosts = ref<PostEntry[] | null>(null)
const moveLoading = ref(false)
async function executeMove(targetSpace: string, targetCategory: string) {
  if (!movingPosts.value) return
  moveLoading.value = true
  try {
    for (const p of movingPosts.value) {
      await movePost(p.space, p.category, p.slug, { target_space: targetSpace, target_category: targetCategory })
    }
    const moved = new Set(movingPosts.value.map(postKey))
    for (const p of posts.value) if (moved.has(postKey(p))) { p.space = targetSpace; p.category = targetCategory }
    movingPosts.value = null
  } catch (e) { error.value = toErrorMessage(e, 'Move failed') }
  finally { moveLoading.value = false }
}

const quickEditSaving = ref(false)
async function handleQuickUpdate(post: PostEntry, data: UpdatePost) {
  quickEditSaving.value = true
  try {
    const updated = await updatePost(post.space, post.category, post.slug, data)
    const idx = posts.value.findIndex(p => postKey(p) === postKey(post))
    if (idx !== -1) posts.value[idx] = { ...posts.value[idx], ...updated }
  } catch (e) { error.value = toErrorMessage(e, 'Update failed') }
  finally { quickEditSaving.value = false }
}
</script>

<template>
  <div class="posts">
    <div class="posts-bar">
      <input v-model="search" class="posts-search" type="text" placeholder="Search posts…" data-testid="kanri-posts-search" />
      <select v-if="!scope" v-model="filterSpace" class="posts-space" data-testid="kanri-posts-space-filter">
        <option value="">All spaces</option>
        <option v-for="s in uniqueSpaces" :key="s" :value="s">{{ s }}</option>
      </select>
      <div class="posts-count">{{ filteredPosts.length }} {{ filteredPosts.length === 1 ? 'post' : 'posts' }}</div>
      <button
        v-if="scope && canWrite"
        class="posts-new" data-testid="kanri-posts-new"
        @click="showNewPost = true"
      ><span class="i-carbon-add"></span> {{ isNotes ? 'New note' : 'New post' }}</button>
    </div>

    <ErrorBanner v-if="error" :message="error" :dismissible="false" />
    <LoadingPlaceholder v-if="loading" text="Loading posts…" />
    <EmptyState v-else-if="!filteredPosts.length && !error">
      <template v-if="!posts.length">No posts yet.</template>
      <template v-else>No matching posts.</template>
    </EmptyState>

    <NotesList
      v-else-if="isNotes"
      :posts="filteredPosts"
      :all-tags="allTags"
      :quick-edit-saving="quickEditSaving"
      @open="openPost"
      @move="movingPosts = $event"
      @delete="deleteAction.request($event)"
    />
    <PostTable
      v-else
      :posts="filteredPosts"
      :tree="isWiki"
      :include-tags="[]"
      :exclude-tags="[]"
      :all-tags="allTags"
      :space-type-map="spaceTypeMap"
      :quick-edit-saving="quickEditSaving"
      @open="openPost"
      @move="movingPosts = $event"
      @delete="deleteAction.request($event)"
      @toggle-include-tag="() => {}"
      @update="handleQuickUpdate"
    />

    <ConfirmModal
      v-if="deleteAction.pending.value"
      :title="deleteAction.pending.value.length === 1 ? 'Move to Trash' : `Trash ${deleteAction.pending.value.length} posts`"
      :message="deleteAction.pending.value.length === 1
        ? `Move '${deleteAction.pending.value[0].title}' to trash? You can restore it later.`
        : `Move ${deleteAction.pending.value.length} posts to trash? You can restore them later.`"
      confirm-label="Move to Trash"
      :loading="deleteAction.loading.value"
      @confirm="executeDelete"
      @close="deleteAction.cancel"
    />
    <MoveModal
      v-if="movingPosts"
      :posts="movingPosts"
      :loading="moveLoading"
      @confirm="executeMove"
      @close="movingPosts = null"
    />
    <NewPostModal
      v-if="showNewPost"
      :initial-space="scope?.slug ?? ''"
      @confirm="handleNewPostConfirm"
      @close="showNewPost = false"
    />
  </div>
</template>

<style scoped>
.posts { padding: 22px 28px; }
.posts-bar { display: flex; align-items: center; gap: 12px; margin-bottom: 16px; }
.posts-search {
  flex: 0 1 320px; font-size: 13px; padding: 7px 12px;
  background: var(--admin-surface); color: var(--admin-fg);
  border: 1px solid var(--admin-border); border-radius: 8px; outline: none;
}
.posts-search:focus { border-color: var(--admin-accent); }
.posts-space {
  font-size: 13px; padding: 7px 10px; background: var(--admin-surface); color: var(--admin-fg);
  border: 1px solid var(--admin-border); border-radius: 8px;
}
.posts-count { font-size: 12px; color: var(--admin-muted); }
.posts-new {
  margin-left: auto; display: inline-flex; align-items: center; gap: 6px;
  background: var(--admin-accent); color: #fff; border: none; border-radius: 999px;
  padding: 7px 15px; cursor: pointer; font-size: 12px; font-weight: 500;
}
.posts-new:hover { filter: brightness(1.06); }
</style>
