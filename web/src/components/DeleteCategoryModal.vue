<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { CategoryInfo, PostEntry, PostInfo, SpaceInfo } from '@/api/types'
import type { CategoryDeletionCount } from '@/api/generated'
import { listCategories } from '@/api/client'
import { destinationCategories } from '@/api/categories'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import { spaceOptions } from '@/utils/space-options'
import BaseModal from './ui/BaseModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import Badge from '@/components/ui/Badge.vue'
import { isDraft } from '@/utils/post-status'

const props = defineProps<{
  category: CategoryInfo
  posts: (PostInfo & Pick<PostEntry, 'status'>)[]
  /** Everything the delete moves, drafts of other writers included; `posts` lists only what the caller can read. */
  count: CategoryDeletionCount
  spaces: SpaceInfo[]
  currentSpace: string
  loading?: boolean
  /** Shown inside the dialog, above the post list. */
  error?: string
}>()

const emit = defineEmits<{
  confirm: [selectedSlugs: string[], targetSpace?: string, targetCategory?: string]
  close: []
  dismissError: []
}>()

// Selection state
const selected = ref(new Set<string>())

function togglePost(slug: string) {
  const s = new Set(selected.value)
  if (s.has(slug)) s.delete(slug)
  else s.add(slug)
  selected.value = s
}

const allSelected = computed(() =>
  props.posts.length > 0 && selected.value.size === props.posts.length,
)

function toggleAll() {
  if (allSelected.value) {
    selected.value = new Set()
  } else {
    selected.value = new Set(props.posts.map(p => p.slug))
  }
}

// Posts and drafts that go to General: everything the delete moves, less the selected ones.
const toGeneral = computed(() => {
  const drafts = props.posts.filter(post => selected.value.has(post.slug) && isDraft(post)).length
  return {
    posts: Math.max(0, props.count.posts - (selected.value.size - drafts)),
    drafts: Math.max(0, props.count.drafts - drafts),
  }
})

// Destination picker (cascading space → category)
const targetSpace = ref(props.currentSpace)
const targetCategories = ref<CategoryInfo[]>([])
const targetCategory = ref('')
const loadingCategories = ref(false)

async function loadCategories(spaceSlug: string) {
  loadingCategories.value = true
  try {
    const cats = destinationCategories(await listCategories(spaceSlug))
    // Exclude the category being deleted (if same space)
    targetCategories.value = spaceSlug === props.currentSpace
      ? cats.filter(c => c.slug !== props.category.slug)
      : cats
    targetCategory.value = targetCategories.value[0]?.slug ?? ''
  } catch {
    targetCategories.value = []
    targetCategory.value = ''
  } finally {
    loadingCategories.value = false
  }
}

watch(targetSpace, (s) => loadCategories(s), { immediate: true })

const targetCategoryOptions = computed(() =>
  targetCategories.value.map(c => ({ ...c, displayName: `${c.name} (${c.post_count})` }))
)

const { t } = useI18n()

const toGeneralText = computed(() => {
  const { posts, drafts } = toGeneral.value
  const postsText = t('components.deleteCategoryModal.posts', posts)
  const draftsText = t('components.deleteCategoryModal.drafts', drafts)
  if (posts > 0 && drafts > 0) {
    return t('components.deleteCategoryModal.bothMovedToGeneral', { posts: postsText, drafts: draftsText })
  }
  if (posts > 0 || drafts > 0) {
    return t('components.deleteCategoryModal.movedToGeneral', { items: posts > 0 ? postsText : draftsText })
  }
  return ''
})

// Confirm handler
function handleConfirm() {
  const slugs = [...selected.value]
  if (slugs.length > 0 && targetCategory.value) {
    emit(
      'confirm',
      slugs,
      targetSpace.value !== props.currentSpace ? targetSpace.value : undefined,
      targetCategory.value,
    )
  } else {
    // No selection → all posts go to general
    emit('confirm', [])
  }
}
</script>

<template>
  <BaseModal :title="t('components.deleteCategoryModal.title', { name: category.name })" width="480px" max-height="80vh" @close="emit('close')">
    <div class="px-5 py-4 space-y-3 overflow-y-auto">
      <ErrorBanner v-if="error" role="alert" :message="error" @dismiss="emit('dismissError')" />
      <!-- Post list with checkboxes -->
      <div v-if="posts.length > 0" class="border border-admin-border rounded-md divide-y divide-admin-border max-h-[240px] overflow-y-auto">
        <!-- Select all -->
        <label class="flex items-center gap-2 px-3 py-2 cursor-pointer hover:bg-admin-surface sticky top-0 bg-admin-surface border-b border-admin-border z-10">
          <input
            type="checkbox"
            :checked="allSelected"
            :indeterminate="selected.size > 0 && !allSelected"
            class="accent-admin-accent"
            @change="toggleAll"
          >
          <span class="text-xs font-medium text-admin-muted">{{ t('components.deleteCategoryModal.selectAll') }}</span>
        </label>

        <!-- Individual posts -->
        <label
          v-for="post in posts"
          :key="post.slug"
          class="flex items-center gap-2 px-3 py-2 cursor-pointer hover:bg-admin-surface"
        >
          <input
            type="checkbox"
            :checked="selected.has(post.slug)"
            class="accent-admin-accent"
            @change="togglePost(post.slug)"
          >
          <span class="text-sm text-admin-fg truncate flex-1">{{ post.title }}</span>
          <span class="text-[10px] text-admin-muted whitespace-nowrap">{{ post.date }}</span>
          <Badge v-if="isDraft(post)" variant="draft" size="xs">{{ t('components.deleteCategoryModal.draft') }}</Badge>
        </label>
      </div>

      <!-- Destination picker (only when posts are selected) -->
      <template v-if="selected.size > 0">
        <p class="text-xs font-medium text-admin-muted">
          {{ t('components.deleteCategoryModal.moveSelectedTo', { count: selected.size }) }}
        </p>
        <div class="flex items-center gap-2">
          <SearchSelect
            v-if="spaces.length > 1"
            v-model="targetSpace"
            :options="spaceOptions(spaces)"
            placeholder="Select space..."
          />
          <SearchSelect
            v-model="targetCategory"
            :options="targetCategoryOptions"
            label-key="displayName"
            placeholder="Select category..."
            :disabled="loadingCategories || targetCategories.length === 0"
          />
        </div>
      </template>

      <p v-if="toGeneralText" data-testid="delete-category-to-general" class="text-xs text-admin-muted">
        {{ toGeneralText }}
      </p>
    </div>

    <template #footer>
      <button
        class="btn-secondary"
        :disabled="loading"
        @click="emit('close')"
      >
        {{ t('components.deleteCategoryModal.cancel') }}
      </button>
      <button
        class="btn-primary"
        :disabled="loading || (selected.size > 0 && !targetCategory)"
        @click="handleConfirm"
      >
        {{ loading ? t('components.deleteCategoryModal.deleting') : t('components.deleteCategoryModal.moveAndDelete') }}
      </button>
    </template>
  </BaseModal>
</template>
