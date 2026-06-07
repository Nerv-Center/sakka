<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { listReadablePosts, listSpaces, listTags, deletePost, movePost, updatePost } from '@/api/client'
import type { PostEntry, SpaceInfo, TagInfo, UpdatePost } from '@/api/types'
import { useConfirmAction } from '@/composables/useConfirmAction'
import { useSpaceRole } from '@/composables/useSpaceRole'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import MoveModal from '@/components/ui/MoveModal.vue'
import NewPostModal from '@/components/ui/NewPostModal.vue'
import TagFilterModal from '@/components/TagFilterModal.vue'
import ContentFilterBar from '@/components/content/ContentFilterBar.vue'
import PostTable from '@/components/content/PostTable.vue'
import NotesList from '@/components/content/NotesList.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const route = useRoute()
const router = useRouter()
const { t } = useI18n()

const posts = ref<PostEntry[]>([])
const spaces = ref<SpaceInfo[]>([])
const allTags = ref<TagInfo[]>([])
const error = ref('')

// Filters (seeded from query params if present)
const search = ref('')
const filterSpace = ref((route.query.space as string) || '')
const filterCategory = ref<string[]>(route.query.category ? [route.query.category as string] : [])
const filterStatus = ref<'' | 'published' | 'draft'>('')
const filterType = ref('')
const includeTags = ref<string[]>([])
const excludeTags = ref<string[]>([])
const showTagFilter = ref(false)

const { loading } = usePageLoad(async () => {
  const [p, s, t] = await Promise.all([listReadablePosts(), listSpaces(), listTags()])
  posts.value = p
  spaces.value = s
  allTags.value = t
}, error)

// Per-space role lookup for the currently-filtered space.
// When no space is selected (filterSpace = '') we have no single target space,
// so canWrite stays false — the button is hidden until the user picks a space
// or until a write succeeds (backend still gates; this is a UX hint only).
const activeSpaceSlug = computed(() => filterSpace.value || null)
const spaceRole = useSpaceRole(activeSpaceSlug)

// Reset category when space changes
watch(filterSpace, () => {
  filterCategory.value = []
})

const uniqueSpaces = computed(() => {
  const set = new Set(posts.value.map(p => p.space))
  return [...set].sort()
})

const uniqueCategories = computed(() => {
  if (!filterSpace.value) return []
  const set = new Set(
    posts.value
      .filter(p => p.space === filterSpace.value)
      .map(p => p.category)
  )
  return [...set].sort()
})

const uniqueTags = computed(() => {
  const counts = new Map<string, number>()
  for (const post of posts.value) {
    for (const tag of post.tags) {
      counts.set(tag, (counts.get(tag) || 0) + 1)
    }
  }
  return [...counts.entries()]
    .sort((a, b) => a[0].localeCompare(b[0]))
    .map(([name, count]) => ({ name, count }))
})

const spaceTypeMap = computed(() => {
  const map: Record<string, string> = {}
  for (const s of spaces.value) map[s.slug] = s.space_type
  return map
})

// When a single space is selected, what type is it?
const activeSpaceType = computed(() =>
  filterSpace.value ? (spaceTypeMap.value[filterSpace.value] ?? 'blog') : ''
)

const spaceOptions = computed(() => [
  { name: 'All spaces', slug: '' },
  ...uniqueSpaces.value.map(s => ({ name: s, slug: s })),
])

const categoryOptions = computed(() =>
  uniqueCategories.value.map(c => ({ name: c, slug: c }))
)

const statusOptions = [
  { name: 'All status', slug: '' },
  { name: 'Published', slug: 'published' },
  { name: 'Draft', slug: 'draft' },
]

const filteredPosts = computed(() => {
  return posts.value.filter(post => {
    if (search.value) {
      const q = search.value.toLowerCase()
      const matches = post.title.toLowerCase().includes(q)
        || post.slug.toLowerCase().includes(q)
        || post.tags.some(t => t.toLowerCase().includes(q))
        || (post.summary?.toLowerCase().includes(q) ?? false)
        || post.space.toLowerCase().includes(q)
        || post.category.toLowerCase().includes(q)
      if (!matches) return false
    }
    if (filterSpace.value && post.space !== filterSpace.value) return false
    if (filterCategory.value.length > 0 && !filterCategory.value.includes(post.category)) return false
    if (filterStatus.value === 'published' && post.draft) return false
    if (filterStatus.value === 'draft' && !post.draft) return false
    if (filterType.value && spaceTypeMap.value[post.space] !== filterType.value) return false
    if (includeTags.value.length > 0 && !post.tags.some(t => includeTags.value.includes(t))) return false
    if (excludeTags.value.length > 0 && post.tags.some(t => excludeTags.value.includes(t))) return false
    return true
  })
})

const hasActiveFilters = computed(() =>
  search.value || filterSpace.value || filterCategory.value.length > 0 || filterStatus.value || filterType.value
  || includeTags.value.length > 0 || excludeTags.value.length > 0
)

const headerCount = computed(() => {
  if (hasActiveFilters.value) {
    return `${filteredPosts.value.length} of ${posts.value.length} posts`
  }
  return `${posts.value.length} posts`
})

function openPost(post: PostEntry) {
  router.push(`/editor/${post.space}/${post.category}/${post.slug}`)
}

const showNewPost = ref(false)

function newPost() {
  showNewPost.value = true
}

function handleNewPostConfirm(space: string, category: string) {
  showNewPost.value = false
  router.push(`/editor/${space}/${category}`)
}

function toggleIncludeTag(tag: string) {
  if (includeTags.value.includes(tag)) {
    includeTags.value = includeTags.value.filter(t => t !== tag)
  } else {
    excludeTags.value = excludeTags.value.filter(t => t !== tag)
    includeTags.value = [...includeTags.value, tag]
  }
}

// --- Delete ---
function postKey(p: PostEntry) {
  return `${p.space}/${p.category}/${p.slug}`
}

const deleteAction = useConfirmAction<PostEntry[]>()

async function executeDelete() {
  await deleteAction.execute(async (items) => {
    try {
      for (const p of items) {
        await deletePost(p.space, p.category, p.slug)
      }
      const deletedKeys = new Set(items.map(postKey))
      posts.value = posts.value.filter(p => !deletedKeys.has(postKey(p)))
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Delete failed')
      throw e
    }
  })
}

// --- Move ---
const movingPosts = ref<PostEntry[] | null>(null)
const moveLoading = ref(false)

async function executeMove(targetSpace: string, targetCategory: string) {
  if (!movingPosts.value) return
  moveLoading.value = true
  try {
    for (const p of movingPosts.value) {
      await movePost(p.space, p.category, p.slug, {
        target_space: targetSpace,
        target_category: targetCategory,
      })
    }
    const movedKeys = new Set(movingPosts.value.map(postKey))
    for (const p of posts.value) {
      if (movedKeys.has(postKey(p))) {
        p.space = targetSpace
        p.category = targetCategory
      }
    }
    movingPosts.value = null
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Move failed')
  } finally {
    moveLoading.value = false
  }
}

// --- Quick edit ---
const quickEditSaving = ref(false)

async function handleQuickUpdate(post: PostEntry, data: UpdatePost) {
  quickEditSaving.value = true
  try {
    const updated = await updatePost(post.space, post.category, post.slug, data)
    const key = `${post.space}/${post.category}/${post.slug}`
    const idx = posts.value.findIndex(p =>
      `${p.space}/${p.category}/${p.slug}` === key
    )
    if (idx !== -1) posts.value[idx] = { ...posts.value[idx], ...updated }
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Update failed')
  } finally {
    quickEditSaving.value = false
  }
}
</script>

<template>
  <PageHeader title="Posts" :count="headerCount">
    <template #actions>
      <!-- "New post/note" is only shown when the user has author+ in the
           active space (per useSpaceRole). When no space is filtered the
           button is hidden — the user must pick a space so we can look up
           their role. The backend still enforces the same rule. -->
      <button
        v-if="spaceRole.canWrite.value"
        class="btn-primary flex items-center gap-1.5"
        @click="newPost"
      >
        <div class="i-carbon-add text-base"></div>
        {{ activeSpaceType === 'notes' ? t('contentPage.newNote') : t('contentPage.newPost') }}
      </button>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <!-- Error -->
    <ErrorBanner v-if="error" :message="error" :dismissible="false" />

    <!-- Filters -->
    <ContentFilterBar
      v-model:search="search"
      v-model:filter-space="filterSpace"
      v-model:filter-category="filterCategory"
      v-model:filter-status="filterStatus"
      v-model:filter-type="filterType"
      v-model:include-tags="includeTags"
      v-model:exclude-tags="excludeTags"
      :space-options="spaceOptions"
      :category-options="categoryOptions"
      :status-options="statusOptions"
      @open-tag-filter="showTagFilter = true"
    />

    <!-- Loading -->
    <LoadingPlaceholder v-if="loading" :text="t('contentPage.loadingPosts')" />

    <!-- Empty -->
    <EmptyState v-else-if="filteredPosts.length === 0 && !error">
      <template v-if="posts.length === 0">{{ t('contentPage.noPostsYet') }}</template>
      <template v-else>{{ t('contentPage.noMatchingPosts') }}</template>
    </EmptyState>

    <!-- Notes list view -->
    <NotesList
      v-else-if="activeSpaceType === 'notes'"
      :posts="filteredPosts"
      :all-tags="allTags"
      :quick-edit-saving="quickEditSaving"
      @open="openPost"
      @move="movingPosts = $event"
      @delete="deleteAction.request($event)"
    />

    <!-- Post table (tree mode for wiki, flat for blog/default) -->
    <PostTable
      v-else
      :posts="filteredPosts"
      :tree="activeSpaceType === 'wiki'"
      :include-tags="includeTags"
      :exclude-tags="excludeTags"
      :all-tags="allTags"
      :space-type-map="spaceTypeMap"
      :quick-edit-saving="quickEditSaving"
      @open="openPost"
      @move="movingPosts = $event"
      @delete="deleteAction.request($event)"
      @toggle-include-tag="toggleIncludeTag"
      @update="handleQuickUpdate"
    />
  </div>

  <!-- Tag filter modal -->
  <TagFilterModal
    v-if="showTagFilter"
    :all-tags="uniqueTags"
    v-model:include-tags="includeTags"
    v-model:exclude-tags="excludeTags"
    @close="showTagFilter = false"
  />

  <!-- Delete confirmation modal -->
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

  <!-- Move modal -->
  <MoveModal
    v-if="movingPosts"
    :posts="movingPosts"
    :loading="moveLoading"
    @confirm="executeMove"
    @close="movingPosts = null"
  />

  <!-- New post modal -->
  <NewPostModal
    v-if="showNewPost"
    :initial-space="filterSpace"
    :initial-category="filterCategory[0] ?? ''"
    @confirm="handleNewPostConfirm"
    @close="showNewPost = false"
  />
</template>
