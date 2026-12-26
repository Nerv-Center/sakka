<script setup lang="ts">
/**
 * Scope-aware posts list — the single post-management surface. One component
 * drives both the house "All posts" view (scope = null → the caller's
 * cross-space readable set, with a Space filter) and a space's Posts tab
 * (scope = that space → locked to it: no Space/Type filter, category-only
 * Location). Reuses the shared ContentFilterBar + PostTable / NotesList list
 * surfaces and the same open/delete/move/quick-edit handlers, so the
 * behaviour lives in one shape. /admin/posts renders this via PostsPage
 * (house); /s/:space/posts renders it via SpaceView (space scope).
 */
import { ref, computed, onMounted, onBeforeUnmount, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import PageHeader from '@/components/ui/PageHeader.vue'
import {
  listReadablePosts, listSpacePosts, listSpaces, listTags, getSettings,
  deletePost, movePost, updatePost,
} from '@/api/client'
import { listEveryBlockedPost } from '@/api/post-lists'
import type { PostEntry, TagInfo, SpaceInfo, SiteConfig, UpdatePost } from '@/api/types'
import { resolveLicense } from '@/editor/resolveLicense'
import { useAuth } from '@/composables/useAuth'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { useSpaceRole } from '@/composables/useSpaceRole'
import ContentFilterBar from '@/components/content/ContentFilterBar.vue'
import TagFilterModal from '@/components/TagFilterModal.vue'
import PostTable from '@/components/content/PostTable.vue'
import PostColumns from '@/components/content/PostColumns.vue'
import { usePostColumns } from '@/components/content/post-columns'
import { postStatus } from '@/utils/post-status'
import { usePublicationClock } from '@/composables/usePublicationClock'
import { useScheduleBlockedLabel } from '@/composables/useScheduleBlockedLabel'
import NotesList from '@/components/content/NotesList.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import MoveModal from '@/components/ui/MoveModal.vue'
import NewPostModal from '@/components/ui/NewPostModal.vue'
import { toErrorMessage } from '@/utils/error'
import { SignedOutError } from '@/api/http-error'

const props = withDefaults(defineProps<{ scope?: SpaceInfo | null; canWrite?: boolean }>(), {
  scope: null,
  canWrite: false,
})

const { t } = useI18n()
/** The editor closed the post after it was saved. A reload does not say so again. */
const saved = history.state?.saved === true
if (saved) history.replaceState({ ...history.state, saved: undefined }, '')
const { isAdmin } = useAuth()
const scheduleBlockedLabel = useScheduleBlockedLabel()
const router = useRouter()

const posts = ref<PostEntry[]>([])
const publicationNow = usePublicationClock(() => posts.value)
const spaces = ref<SpaceInfo[]>([])
const siteConfig = ref<SiteConfig | null>(null)
const allTags = ref<TagInfo[]>([])
const loading = ref(true)
const error = ref('')
const columns = usePostColumns()
const postsRoot = ref<HTMLElement | null>(null)
const compact = ref(false)
let sizeObserver: ResizeObserver | undefined
onMounted(() => {
  if (!postsRoot.value || typeof ResizeObserver === 'undefined') return
  sizeObserver = new ResizeObserver(entries => {
    const width = entries[0]?.contentRect.width
    if (width) compact.value = width <= 660
  })
  sizeObserver.observe(postsRoot.value)
})
onBeforeUnmount(() => sizeObserver?.disconnect())

async function load() {
  loading.value = true
  error.value = ''
  try {
    // Space scope → the RBAC-scoped per-space list. House scope (null) → the
    // cross-space readable list (own drafts + readable spaces' content).
    const loadPosts = props.scope ? listSpacePosts(props.scope.slug) : listReadablePosts()
    const [p, t, s, settings] = await Promise.all([
      loadPosts,
      listTags(),
      // Space-type map for the house view (row labels + the Type filter). In a
      // single space the type is already known from the scope, so skip the call.
      props.scope ? Promise.resolve<SpaceInfo[]>([]) : listSpaces(),
      getSettings().catch(() => null),
    ])
    posts.value = p
    allTags.value = t
    spaces.value = s
    siteConfig.value = settings?.config ?? null
  } catch (e) {
    error.value = toErrorMessage(e, 'Could not load posts. Reload the page to try again.')
  } finally {
    loading.value = false
  }
}
onMounted(load)

/** The license a post without its own license gets: its space's default, else the instance's. */
function defaultLicenseFor(post: PostEntry): string {
  const space = props.scope ?? spaces.value.find(s => s.slug === post.space)
  return resolveLicense(null, space, siteConfig.value).name
}

// --- Filters ---
const search = ref('')
const filterSpace = ref('')          // house view only
const filterCategory = ref<string[]>([])
const filterStatus = ref('')
const filterType = ref('')           // house view only
const includeTags = ref<string[]>([])
const excludeTags = ref<string[]>([])
const showTagFilter = ref(false)

// Categories are per-space, so reset the category filter when the house Space
// filter changes.
watch(filterSpace, () => { filterCategory.value = [] })

const scopeSlug = computed(() => props.scope?.slug ?? null)

// `posts` can stop before the last blocked post, so the Schedule blocked filter asks the server for all of them.
const blockedPosts = ref<PostEntry[]>([])
const blockedLoading = ref(false)
const blockedError = ref('')
const showsBlocked = computed(() => filterStatus.value === 'scheduleBlocked')
let blockedRequest = 0
async function loadBlocked() {
  const current = ++blockedRequest
  blockedLoading.value = true
  blockedError.value = ''
  try {
    const found = await listEveryBlockedPost(scopeSlug.value)
    if (current === blockedRequest) blockedPosts.value = found
  } catch (e) {
    if (current === blockedRequest) blockedError.value = toErrorMessage(e, 'Could not load posts. Reload the page to try again.')
  } finally {
    if (current === blockedRequest) blockedLoading.value = false
  }
}
watch(showsBlocked, shown => { if (shown) void loadBlocked() })
const listedPosts = computed(() => showsBlocked.value ? blockedPosts.value : posts.value)
const everyPost = computed(() => [...posts.value, ...blockedPosts.value])
const listLoading = computed(() => loading.value || (showsBlocked.value && blockedLoading.value))
const listError = computed(() => error.value || (showsBlocked.value ? blockedError.value : ''))
const retry = () => error.value ? load() : loadBlocked()

// The "active" space for categories/role: the scope, or (house) the selected
// Space filter.
const targetSpaceSlug = computed(() => scopeSlug.value ?? (filterSpace.value || null))

const spaceTypeMap = computed<Record<string, string>>(() => {
  if (props.scope) return { [props.scope.slug]: props.scope.space_type }
  const m: Record<string, string> = {}
  for (const s of spaces.value) m[s.slug] = s.space_type
  return m
})

// The list type is fixed in a single space; in the house view it's only known
// once one Space is selected (otherwise the list is mixed → flat table).
const activeSpaceType = computed(() => {
  if (props.scope) return props.scope.space_type
  if (filterSpace.value) return spaceTypeMap.value[filterSpace.value] ?? 'blog'
  return ''
})
const isWiki = computed(() => activeSpaceType.value === 'wiki')
const isNotes = computed(() => activeSpaceType.value === 'notes')

// --- Filter-bar options ---
const uniqueSpaces = computed(() => [...new Set(everyPost.value.map(p => p.space))].sort())
const spaceOptions = computed(() => [
  { name: t('kanri.panels.postsPanel.allSpaces'), slug: '' },
  ...uniqueSpaces.value.map(s => ({ name: s, slug: s })),
])
const categoryOptions = computed(() => {
  const target = targetSpaceSlug.value
  if (!target) return []
  const set = new Set(everyPost.value.filter(p => p.space === target).map(p => p.category))
  return [...set].sort().map(c => ({ name: c, slug: c }))
})
const statusOptions = computed(() => [
  { name: t('kanri.panels.postsPanel.allStatus'), slug: '' },
  { name: t('kanri.panels.postsPanel.published'), slug: 'published' },
  { name: t('kanri.panels.postsPanel.draft'), slug: 'draft' },
  { name: t('content.postTable.statusScheduled'), slug: 'scheduled' },
  { name: scheduleBlockedLabel(), slug: 'scheduleBlocked' },
])

// Tag list for the modal (name + count over the listed posts).
const tagOptions = computed(() => {
  const counts = new Map<string, number>()
  for (const post of listedPosts.value)
    for (const tag of post.tags) counts.set(tag, (counts.get(tag) || 0) + 1)
  return [...counts.entries()]
    .sort((a, b) => a[0].localeCompare(b[0]))
    .map(([name, count]) => ({ name, count }))
})

const filteredPosts = computed(() => listedPosts.value.filter(p => {
  if (scopeSlug.value) { if (p.space !== scopeSlug.value) return false }
  else if (filterSpace.value && p.space !== filterSpace.value) return false
  if (search.value) {
    const q = search.value.toLowerCase()
    if (!(p.title.toLowerCase().includes(q)
      || p.slug.toLowerCase().includes(q)
      || p.space.toLowerCase().includes(q)
      || p.category.toLowerCase().includes(q)
      || (p.summary?.toLowerCase().includes(q) ?? false)
      || p.tags.some(t => t.toLowerCase().includes(q)))) return false
  }
  if (filterCategory.value.length && !filterCategory.value.includes(p.category)) return false
  if (filterStatus.value && postStatus(p, publicationNow.value) !== filterStatus.value) return false
  if (!scopeSlug.value && filterType.value && spaceTypeMap.value[p.space] !== filterType.value) return false
  if (includeTags.value.length && !p.tags.some(t => includeTags.value.includes(t))) return false
  if (excludeTags.value.length && p.tags.some(t => excludeTags.value.includes(t))) return false
  return true
}))

const hasActiveFilters = computed(() =>
  !!(search.value || filterSpace.value || filterCategory.value.length || filterStatus.value
    || filterType.value || includeTags.value.length || excludeTags.value.length))

const countLabel = computed(() => hasActiveFilters.value
  ? t('kanri.panels.postsPanel.filteredCount', { shown: filteredPosts.value.length, n: listedPosts.value.length })
  : t('kanri.panels.postsPanel.count', { n: posts.value.length }))

// --- Write affordance ---
// Space scope → the role SpaceView already fetched (passed via canWrite). House
// scope → look up the selected Space filter so the "New post" button appears
// once the user picks a space they may write in (admins always may).
const houseRoleSlug = computed(() => props.scope ? null : (filterSpace.value || null))
const houseRole = useSpaceRole(houseRoleSlug)
const canWriteHere = computed(() => props.scope ? props.canWrite : houseRole.canWrite.value)
const newTargetSpace = computed(() => props.scope?.slug ?? (filterSpace.value || ''))

const showNewPost = ref(false)
function handleNewPostConfirm(space: string, category: string) {
  showNewPost.value = false
  router.push(`/write/${space}/${category}`)
}

function openPost(p: PostEntry) { router.push(`/write/${p.space}/${p.category}/${p.slug}`) }

function toggleIncludeTag(tag: string) {
  if (includeTags.value.includes(tag)) {
    includeTags.value = includeTags.value.filter(t => t !== tag)
  } else {
    excludeTags.value = excludeTags.value.filter(t => t !== tag)
    includeTags.value = [...includeTags.value, tag]
  }
}

// --- delete / move / quick-edit ---
const postKey = (p: PostEntry) => `${p.space}/${p.category}/${p.slug}`
// A bulk action tries every post in order; the ones that fail are listed here. Once the session has ended
// it stops, and every post not yet done is listed with that reason.
const bulkFailures = ref<{ post: PostEntry; reason: string }[]>([])
const bulkFailureAction = ref<'delete' | 'move'>('delete')

/** Runs `action` on each post in order and returns the keys of the posts it succeeded on. */
async function runEach(items: PostEntry[], kind: 'delete' | 'move', action: (p: PostEntry) => Promise<unknown>) {
  bulkFailures.value = []
  bulkFailureAction.value = kind
  const done = new Set<string>()
  const failures: { post: PostEntry; reason: string }[] = []
  for (const [index, p] of items.entries()) {
    try {
      await action(p)
      done.add(postKey(p))
    } catch (e) {
      if (e instanceof SignedOutError) {
        failures.push(...items.slice(index).map(post => ({ post, reason: e.message })))
        break
      }
      failures.push({ post: p, reason: toErrorMessage(e) })
    }
  }
  bulkFailures.value = failures
  return done
}

const deleteAction = useConfirmAction<PostEntry[]>()
async function executeDelete() {
  await deleteAction.execute(async (items) => {
    const gone = await runEach(items, 'delete', p => deletePost(p.space, p.category, p.slug))
    for (const list of [posts, blockedPosts]) list.value = list.value.filter(p => !gone.has(postKey(p)))
  })
}

const movingPosts = ref<PostEntry[] | null>(null)
const moveLoading = ref(false)
async function executeMove(targetSpace: string, targetCategory: string) {
  if (!movingPosts.value) return
  moveLoading.value = true
  try {
    const moved = await runEach(movingPosts.value, 'move', p =>
      movePost(p.space, p.category, p.slug, { target_space: targetSpace, target_category: targetCategory }))
    for (const p of everyPost.value) if (moved.has(postKey(p))) { p.space = targetSpace; p.category = targetCategory }
    movingPosts.value = null
  } finally { moveLoading.value = false }
}

const bulkFailureMessage = computed(() => t(
  bulkFailureAction.value === 'delete' ? 'kanri.panels.postsPanel.deleteFailed' : 'kanri.panels.postsPanel.moveFailed',
  bulkFailures.value.length,
))
const bulkFailureLines = computed(() => bulkFailures.value.map(({ post, reason }) =>
  t('kanri.panels.postsPanel.failureLine', { title: post.title, reason })))

async function handleQuickUpdate(post: PostEntry, data: UpdatePost): Promise<void> {
  const updated = await updatePost(post.space, post.category, post.slug, data)
  const key = postKey(post)
  for (const list of [posts, blockedPosts]) {
    const idx = list.value.findIndex(p => postKey(p) === key)
    // Single-post responses use Unix seconds; list responses use DB milliseconds.
    // Preserve the list's unit when merging the update response.
    // The answer can have the visibility of an old public version, and a quick edit does not change it.
    if (idx !== -1) list.value[idx] = { ...list.value[idx]!, ...updated, visibility: list.value[idx]!.visibility }
  }
  await refreshStatus(key, data.draft === false)
}

/**
 * Shows the state and the visibility of a saved post, which only the lists give. The save stands when they cannot be read.
 * A post that was just published is a draft in the lists until the site is built.
 */
async function refreshStatus(key: string, isPublished: boolean) {
  const request = blockedRequest
  try {
    const [listed, blocked] = await Promise.all([
      props.scope ? listSpacePosts(props.scope.slug) : listReadablePosts(),
      showsBlocked.value ? listEveryBlockedPost(scopeSlug.value) : null,
    ])
    if (blocked && request === blockedRequest) blockedPosts.value = blocked
    const fresh = [...listed, ...(blocked ?? [])].find(p => postKey(p) === key)
    const row = posts.value.find(p => postKey(p) === key)
    if (row && fresh) {
      const isWaiting = isPublished && fresh.status?.state === 'draft'
      row.status = isWaiting ? { ...fresh.status!, state: 'published', draftDiffers: false } : fresh.status
      row.visibility = fresh.visibility
      row.limited_editing = fresh.limited_editing
    // The user could see the post only while it was blocked.
    } else if (row?.status?.state === 'scheduleBlocked') posts.value = posts.value.filter(p => postKey(p) !== key)
  } catch { /* The row keeps the state it had. */ }
}
</script>

<template>
  <div ref="postsRoot" class="posts">
    <PageHeader :title="t('kanri.shell.nav.views.posts')" :count="countLabel">
      <template #actions>
        <span v-if="saved" role="status" class="text-xs text-admin-success-text" data-testid="kanri-posts-saved">{{ t('editor.editorStatusBar.saved') }}</span>
        <button
          v-if="canWriteHere && newTargetSpace"
          type="button" class="btn-primary flex items-center gap-1.5 shrink-0 whitespace-nowrap" data-testid="kanri-posts-new"
          @click="showNewPost = true"
        >
          <div class="i-carbon-add text-sm" aria-hidden="true" />
          {{ isNotes ? t('kanri.panels.postsPanel.newNote') : t('kanri.panels.postsPanel.newPost') }}
        </button>
      </template>
    </PageHeader>

    <div class="posts-body">
      <ContentFilterBar
        v-if="!loading && !error && posts.length"
        v-model:search="search"
        v-model:filter-space="filterSpace"
        v-model:filter-category="filterCategory"
        v-model:filter-status="filterStatus"
        v-model:filter-type="filterType"
        v-model:include-tags="includeTags"
        v-model:exclude-tags="excludeTags"
        :compact="compact"
        :space-options="spaceOptions"
        :category-options="categoryOptions"
        :status-options="statusOptions"
        :show-space="!scope"
        :show-type="!scope"
        @open-tag-filter="showTagFilter = true"
      >
        <template v-if="!isNotes && !compact" #actions><PostColumns v-model="columns" :hide-space="!!scope" /></template>
      </ContentFilterBar>

      <div v-if="listError" class="posts-error">
        <ErrorBanner :message="listError" :dismissible="false" />
        <button class="btn-secondary" type="button" @click="retry">{{ t('content.quickEditRow.retry') }}</button>
      </div>
      <ErrorBanner
        v-if="bulkFailures.length"
        data-testid="kanri-posts-bulk-failures"
        :message="bulkFailureMessage"
        :details="bulkFailureLines"
        @dismiss="bulkFailures = []"
      />
      <LoadingPlaceholder v-if="listLoading" :text="t('kanri.panels.postsPanel.loadingPosts')" />
      <EmptyState v-else-if="!filteredPosts.length && !listError" compact data-testid="kanri-posts-empty">
        <template v-if="!posts.length">{{ t('kanri.panels.postsPanel.noPostsYet') }}</template>
        <template v-else>{{ t('kanri.panels.postsPanel.noMatchingPosts') }}</template>
      </EmptyState>

      <NotesList
        v-else-if="isNotes && !listError"
        :posts="filteredPosts"
        :all-tags="allTags"
        :quick-edit-saving="false"
        @open="openPost"
        @move="movingPosts = $event"
        @delete="deleteAction.request($event)"
      />
      <PostTable
        v-else-if="filteredPosts.length && !listError"
        :posts="filteredPosts"
        :tree="isWiki"
        :include-tags="includeTags"
        :exclude-tags="excludeTags"
        :all-tags="allTags"
        :space-type-map="spaceTypeMap"
        :hide-space="!!scope"
        :default-license="defaultLicenseFor"
        :save-post="handleQuickUpdate"
        :columns="columns"
        @open="openPost"
        @move="movingPosts = $event"
        @delete="deleteAction.request($event)"
        @toggle-include-tag="toggleIncludeTag"
      />

      <TagFilterModal
        v-if="showTagFilter"
        :all-tags="tagOptions"
        v-model:include-tags="includeTags"
        v-model:exclude-tags="excludeTags"
        @close="showTagFilter = false"
      />

      <ConfirmModal
        v-if="deleteAction.pending.value"
        :title="deleteAction.pending.value.length === 1 ? t('kanri.panels.postsPanel.moveToTrash') : t('kanri.panels.postsPanel.trashNPosts', { n: deleteAction.pending.value.length })"
        :message="deleteAction.pending.value.length === 1
          ? t(isAdmin ? 'kanri.panels.postsPanel.moveToTrashConfirmOne' : 'kanri.panels.postsPanel.moveToTrashConfirmOneNonAdmin', { title: deleteAction.pending.value[0]!.title })
          : t(isAdmin ? 'kanri.panels.postsPanel.moveToTrashConfirmMany' : 'kanri.panels.postsPanel.moveToTrashConfirmManyNonAdmin', { n: deleteAction.pending.value.length })"
        :confirm-label="t('kanri.panels.postsPanel.moveToTrash')"
        :loading="deleteAction.loading.value"
        @confirm="executeDelete"
        @cancel="deleteAction.cancel"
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
        :initial-space="newTargetSpace"
        :initial-category="filterCategory[0] ?? ''"
        @confirm="handleNewPostConfirm"
        @close="showNewPost = false"
      />
    </div>
  </div>
</template>

<style scoped>
.posts { min-width: 0; container: posts / inline-size; }
.posts-body { padding: 22px 32px; }
.posts-error { margin-bottom: 16px; }
@media (max-width: 600px) { .posts-body { padding: 18px 12px; } }
</style>
