<script setup lang="ts">
import { ref, computed, nextTick, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import { listPosts, createCategory, updateCategory, deleteCategory, countCategoryDeletion } from '@/api/client'
import type { CategoryDeletionCount } from '@/api/generated'
import type { SpaceInfo, CategoryInfo, PostInfo } from '@/api/types'
import { useColorPicker } from '@/composables/useColorPicker'
import type { SpaceCategories } from '@/composables/useSpaceCategories'
import { colorToHex } from '@/utils/css-vars'
import { toErrorMessage } from '@/utils/error'
import CategoryDeletionStatus from '@/components/CategoryDeletionStatus.vue'
import DeleteCategoryModal from '@/components/DeleteCategoryModal.vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import MediaImage from '@/components/ui/MediaImage.vue'
import SectionCard from '@/components/ui/SectionCard.vue'

const { slug, spaces, list } = defineProps<{
  slug: string
  /** Every space a deleted category's posts can move to. */
  spaces: SpaceInfo[]
  /** Of this space, and the same object for as long as this component is shown. */
  list: SpaceCategories
}>()

const { t } = useI18n()
// Its `error` is not the one of a delete whose dialog is open.
const {
  categories, error, deletions, notices, formatCount,
  loadCategories, reloadCategories, addCategory, applySaved, removeCategory,
} = list

const errorBanner = ref<InstanceType<typeof ErrorBanner> | null>(null)
watch(error, (message) => {
  if (message) errorBanner.value?.$el.scrollIntoView?.({ block: 'nearest' })
}, { flush: 'post' })

const showNewCategory = ref(false)
const newCategoryName = ref('')
const newCategoryInput = ref<HTMLInputElement | null>(null)
const creatingCategory = ref(false)
const editingCategory = ref<string | null>(null)
const editName = ref('')
const deletingCategory = ref<CategoryInfo | null>(null)
const deletingPosts = ref<PostInfo[]>([])
/** What the delete of `deletingCategory` moves, drafts of other writers included. */
const deletingCount = ref<CategoryDeletionCount>({ posts: 0, drafts: 0 })
const deleteLoading = ref(false)
const confirmDeleteEmpty = ref<CategoryInfo | null>(null)
/** The error of the last delete, shown in its open dialog. */
const deleteError = ref('')

/** The category whose Stop, Resume or Keep request is on its way. */
const deletionBusy = ref<string | null>(null)

function postCountLabel(cat: CategoryInfo): string {
  const deletion = deletions.forCategory(cat.slug)
  const n = deletion ? deletion.remaining : cat.post_count
  return t('pages.spaceEditorPage.postCount', { n: formatCount(n) }, n)
}

async function handleDeletionAction(action: 'stop' | 'resume' | 'keep', category: string) {
  deletionBusy.value = category
  error.value = ''
  try {
    await deletions[action](category)
    if (action === 'keep') await loadCategories()
  } catch (e: unknown) {
    error.value = toErrorMessage(e)
    // The delete may have changed elsewhere; show its current state.
    await deletions.load().catch(() => {})
  } finally {
    deletionBusy.value = null
  }
}

// --- Category icon picker ---
const iconPickerCatSlug = ref<string | null>(null)

function openIconPicker(cat: CategoryInfo) {
  iconPickerCatSlug.value = cat.slug
}

function handleIconSelect(url: string) {
  const filename = url.replace(/^\/media\//, '')
  const catSlug = iconPickerCatSlug.value
  iconPickerCatSlug.value = null
  if (catSlug) void updateCatField(catSlug, 'icon', filename)
}

// --- Category color picker ---
const { openPicker, pickerPanel, togglePicker, handlePickerChange } = useColorPicker()
const pickerCatSlug = ref<string | null>(null)

function openColorPickerAt(cat: CategoryInfo, event: MouseEvent) {
  pickerCatSlug.value = cat.slug
  togglePicker(cat.slug, event.currentTarget as HTMLElement)
}

const pickerCat = computed(() => {
  if (!pickerCatSlug.value) return null
  return categories.value.find(c => c.slug === pickerCatSlug.value) ?? null
})

// --- Category CRUD ---

async function toggleNewCategory() {
  showNewCategory.value = !showNewCategory.value
  await nextTick()
  newCategoryInput.value?.focus()
}

async function handleCreateCategory() {
  if (!newCategoryName.value.trim()) return
  creatingCategory.value = true
  error.value = ''
  try {
    const cat = await createCategory(slug, { name: newCategoryName.value.trim() })
    addCategory(cat)
    newCategoryName.value = ''
    showNewCategory.value = false
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not create category. Try again.')
  } finally {
    creatingCategory.value = false
  }
}

/** An array because the field is in a list. One row at a time has it. */
const renameInputs = ref<HTMLInputElement[]>([])

async function startRename(cat: CategoryInfo) {
  editingCategory.value = cat.slug
  editName.value = cat.name
  await nextTick()
  renameInputs.value[0]?.focus()
  renameInputs.value[0]?.select()
}

async function finishRename(cat: CategoryInfo) {
  // Enter and Escape remove the field, which then loses the focus.
  if (editingCategory.value !== cat.slug) return
  const trimmed = editName.value.trim()
  editingCategory.value = null
  if (!trimmed || trimmed === cat.name) return

  error.value = ''
  try {
    applySaved(cat.slug, await updateCategory(slug, cat.slug, { name: trimmed }))
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not rename category. Try again.')
  }
}

/** The newest value of every icon and color that is being saved, by category and field. */
const unsavedValues = new Map<string, string>()

/**
 * Shows a new icon or color at once and saves it; an empty text removes it.
 * Dragging in the color picker changes the value many times a second, so one
 * save per field runs at a time and the next one sends the newest value. If
 * that one is refused, the row shows what was saved last.
 */
async function updateCatField(category: string, field: 'icon' | 'color', value: string) {
  const key = `${category} ${field}`
  const isSaving = unsavedValues.has(key)
  unsavedValues.set(key, value)
  const cat = categories.value.find(c => c.slug === category)
  let saved = cat?.[field]
  if (cat) cat[field] = value || null
  if (isSaving) return

  const earlierError = error.value
  let refusal: string
  let sent: string
  do {
    sent = unsavedValues.get(key)!
    refusal = ''
    try {
      saved = (await updateCategory(slug, category, { [field]: sent }))[field]
    } catch (e: unknown) {
      refusal = toErrorMessage(e, `Could not update category ${field}. Try again.`)
    }
  } while (unsavedValues.get(key) !== sent)
  unsavedValues.delete(key)
  applySaved(category, { [field]: saved || null })
  if (refusal) error.value = refusal
  // A message that appeared during the save belongs to another action.
  else if (error.value === earlierError) error.value = ''
}

let lastDeleteRequest = 0
async function startDelete(cat: CategoryInfo) {
  const request = ++lastDeleteRequest
  deleteError.value = ''
  error.value = ''
  try {
    // The category's post count leaves out drafts, so it cannot tell an empty category.
    const [count, posts] = await Promise.all([countCategoryDeletion(slug, cat.slug), listPosts(slug, cat.slug)])
    // Another category's delete button was pressed in the meantime.
    if (request !== lastDeleteRequest) return
    if (count.posts + count.drafts === 0) {
      confirmDeleteEmpty.value = cat
      return
    }
    deletingCount.value = count
    deletingPosts.value = posts
    deletingCategory.value = cat
  } catch (e: unknown) {
    if (request !== lastDeleteRequest) return
    error.value = toErrorMessage(e, 'Could not load posts. Reload the page to try again.')
  }
}

/**
 * Whether the delete of `category` went ahead although its request failed: the
 * response can be lost after the server started or finished the delete. Reads
 * the deletes and the categories again, so the page shows what happened.
 */
async function deleteWentAhead(category: string): Promise<boolean> {
  await Promise.all([
    deletions.load().catch(() => {}),
    loadCategories().catch(() => {}),
  ])
  return deletions.forCategory(category) !== undefined || !categories.value.some(c => c.slug === category)
}

async function handleDeleteEmpty() {
  if (!confirmDeleteEmpty.value) return
  const category = confirmDeleteEmpty.value.slug
  deleteLoading.value = true
  deleteError.value = ''
  try {
    const result = await deleteCategory(slug, category)
    if ('deletion' in result) {
      deletions.add(result.deletion)
    } else {
      removeCategory(category)
    }
    confirmDeleteEmpty.value = null
  } catch (e: unknown) {
    if (await deleteWentAhead(category)) confirmDeleteEmpty.value = null
    else deleteError.value = toErrorMessage(e, 'Could not delete category. Try again.')
  } finally {
    deleteLoading.value = false
  }
}

async function handleDeleteCategory(
  selectedSlugs: string[],
  targetSpace?: string,
  targetCategory?: string,
) {
  if (!deletingCategory.value) return
  const category = deletingCategory.value.slug
  deleteLoading.value = true
  deleteError.value = ''
  try {
    const result = await deleteCategory(slug, category, {
      selected_posts: selectedSlugs,
      target_space: targetSpace,
      target_category: targetCategory,
    })
    if ('deletion' in result) {
      deletions.add(result.deletion)
      deletingCategory.value = null
      deletingPosts.value = []
      return
    }
    removeCategory(category)
    deletingCategory.value = null
    deletingPosts.value = []
    void reloadCategories()
  } catch (e: unknown) {
    if (await deleteWentAhead(category)) {
      deletingCategory.value = null
      deletingPosts.value = []
    } else {
      deleteError.value = toErrorMessage(e, 'Could not delete category. Try again.')
    }
  } finally {
    deleteLoading.value = false
  }
}
</script>

<template>
  <SectionCard>
    <div class="flex items-center gap-2 mb-3">
      <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider">{{ t('pages.spaceEditorPage.sectionCategories') }}</h3>
      <div class="flex-1"></div>
      <button
        class="text-xs text-admin-accent hover:text-admin-accent bg-transparent border-none cursor-pointer flex items-center gap-0.5"
        @click="toggleNewCategory"
      >
        <div class="i-carbon-add text-sm"></div>
        {{ showNewCategory ? t('pages.spaceEditorPage.cancel') : t('pages.spaceEditorPage.new') }}
      </button>
    </div>

    <ErrorBanner v-if="error" ref="errorBanner" role="alert" :message="error" @dismiss="error = ''" />

    <!-- New category form -->
    <div v-if="showNewCategory" class="mb-3 flex items-center gap-2">
      <input
        ref="newCategoryInput"
              v-model="newCategoryName"
        type="text"
        :placeholder="t('pages.spaceEditorPage.placeholderCategoryName')"
        class="flex-1 px-2 py-1 text-sm rounded border border-admin-border bg-admin-surface outline-none focus:border-admin-accent"
        @keydown.enter="handleCreateCategory"
        @keydown.escape="showNewCategory = false"
      >
      <button
        class="px-2.5 py-1 text-xs rounded-md bg-admin-accent text-admin-accent-fg hover:opacity-90 transition-opacity disabled:opacity-50 border-none cursor-pointer"
        :disabled="!newCategoryName.trim() || creatingCategory"
        @click="handleCreateCategory"
      >
        {{ creatingCategory ? t('pages.spaceEditorPage.creating') : t('pages.spaceEditorPage.create') }}
      </button>
    </div>

    <!-- Finished deletes -->
    <div
      v-for="notice in notices"
      :key="notice.id"
      data-testid="category-deleted-notice"
      class="flex items-center gap-2 mb-2.5 px-2.5 py-2 rounded-md border border-solid border-admin-border text-[13px] text-admin-success-text"
    >
      <div class="i-carbon-checkmark shrink-0 text-sm" aria-hidden="true"></div>
      <span class="min-w-0">{{ notice.text }}</span>
      <button
        type="button"
        class="ml-auto shrink-0 text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer p-1"
        :title="t('categoryDeletion.dismiss')"
        :aria-label="t('categoryDeletion.dismiss')"
        @click="notices = notices.filter(n => n.id !== notice.id)"
      >
        <div class="i-carbon-close block text-xs"></div>
      </button>
    </div>

    <!-- Category list -->
    <EmptyState v-if="categories.length === 0 && !showNewCategory" compact>{{ t('pages.spaceEditorPage.noCategoriesYet') }}</EmptyState>
    <div v-else class="divide-y divide-admin-border">
      <div
        v-for="cat in categories"
        :key="cat.slug"
        :data-testid="`category-row-${cat.slug}`"
        class="py-2 flex items-center gap-2"
        :class="{ 'flex-wrap': deletions.forCategory(cat.slug) }"
      >
        <!-- Color dot -->
        <button
          type="button"
          class="cat-color-swatch"
          :class="{ 'opacity-45': deletions.forCategory(cat.slug) }"
          :disabled="!!deletions.forCategory(cat.slug)"
          :style="{ background: cat.color || '#d1d5db' }"
          :title="t('pages.spaceEditorPage.titleCategoryColor')"
          @click="openColorPickerAt(cat, $event)"
        ></button>

        <!-- Icon -->
        <div class="relative">
          <button
            class="cat-icon-btn"
            :class="{ 'opacity-45': deletions.forCategory(cat.slug) }"
            :disabled="!!deletions.forCategory(cat.slug)"
            :title="t('pages.spaceEditorPage.titleSetIcon')"
            @click="openIconPicker(cat)"
          >
            <MediaImage v-if="cat.icon" :src="cat.icon" alt="" class="cat-icon-preview" />
            <div v-else class="i-carbon-image text-xs text-admin-muted"></div>
          </button>
          <button
            v-if="cat.icon && !deletions.forCategory(cat.slug)"
            class="cat-icon-remove"
            :title="t('pages.spaceEditorPage.titleRemoveIcon')"
            @click="updateCatField(cat.slug, 'icon', '')"
          >&times;</button>
        </div>

        <!-- Name (editable) -->
        <div class="flex-1 min-w-0">
          <template v-if="editingCategory === cat.slug">
            <input
              ref="renameInputs"
              v-model="editName"
              type="text"
              class="w-full px-1.5 py-0.5 text-sm rounded border border-admin-accent bg-admin-surface outline-none focus:border-admin-accent"
              @keydown.enter="finishRename(cat)"
              @keydown.escape="editingCategory = null"
              @blur="finishRename(cat)"
            >
          </template>
          <template v-else>
            <button
              class="text-sm text-admin-fg enabled:hover:text-admin-accent bg-transparent border-none cursor-pointer disabled:cursor-default p-0 transition-colors text-left"
              :disabled="!!deletions.forCategory(cat.slug)"
              :title="t('pages.spaceEditorPage.titleClickToRename')"
              @click="startRename(cat)"
            >
              {{ cat.name }}
            </button>
            <div class="text-[10px] text-admin-muted font-mono">{{ cat.slug }}</div>
          </template>
        </div>

        <!-- Post count -->
        <span class="text-xs text-admin-muted whitespace-nowrap">
          {{ postCountLabel(cat) }}
        </span>

        <!-- Delete (hidden for "general") -->
        <button
          v-if="cat.slug !== 'general' && !deletions.forCategory(cat.slug)"
          class="text-admin-muted hover:text-admin-danger-text bg-transparent border-none cursor-pointer p-1 rounded hover:bg-admin-danger-soft transition-colors"
          :title="t('pages.spaceEditorPage.titleDeleteCategory')"
          @click="startDelete(cat)"
        >
          <div class="i-carbon-trash-can block text-sm"></div>
        </button>

        <!-- Progress of this category's delete -->
        <CategoryDeletionStatus
          v-if="deletions.forCategory(cat.slug)"
          :deletion="deletions.forCategory(cat.slug)!"
          :busy="deletionBusy === cat.slug"
          @stop="handleDeletionAction('stop', cat.slug)"
          @resume="handleDeletionAction('resume', cat.slug)"
          @keep="handleDeletionAction('keep', cat.slug)"
        />
      </div>
    </div>

    <!-- Empty category confirm -->
    <ConfirmModal
      v-if="confirmDeleteEmpty"
      :title="`Delete &quot;${confirmDeleteEmpty.name}&quot;`"
      :message="t('pages.spaceEditorPage.deleteCategoryEmptyMsg')"
      :confirm-label="t('pages.spaceEditorPage.delete')"
      :loading="deleteLoading"
      :error="deleteError"
      @confirm="handleDeleteEmpty"
      @dismiss-error="deleteError = ''"
      @cancel="confirmDeleteEmpty = null"
    />

    <!-- Category color picker -->
    <div ref="pickerPanel" data-color-picker class="color-picker-panel">
      <ChromePicker
        v-if="openPicker && pickerCat"
        :model-value="colorToHex(pickerCat.color || '#6366f1')"
        @update:model-value="handlePickerChange(pickerCat!.slug, $event, (category, hex) => updateCatField(category, 'color', hex))"
      />
    </div>

    <!-- Delete category with post picker -->
    <DeleteCategoryModal
      v-if="deletingCategory"
      :category="deletingCategory"
      :posts="deletingPosts"
      :count="deletingCount"
      :spaces="spaces"
      :current-space="slug"
      :loading="deleteLoading"
      :error="deleteError"
      @confirm="handleDeleteCategory"
      @dismiss-error="deleteError = ''"
      @close="deletingCategory = null; deletingPosts = []"
    />

    <!-- Category icon picker -->
    <MediaPickerModal
      v-if="iconPickerCatSlug"
      :upload-space="slug"
      @select="handleIconSelect"
      @close="iconPickerCatSlug = null"
    />
  </SectionCard>
</template>

<style scoped>
.cat-icon-btn {
  width: 1.25rem;
  height: 1.25rem;
  border-radius: 4px;
  border: 1px dashed var(--admin-border);
  cursor: pointer;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--admin-surface);
  padding: 0;
  overflow: hidden;
  transition: border-color 0.15s;
}
.cat-icon-btn:disabled {
  cursor: default;
}
.cat-icon-btn:enabled:hover {
  border-color: var(--admin-accent);
  border-style: solid;
}
.cat-icon-preview {
  width: 100%;
  height: 100%;
  object-fit: contain;
}
.cat-icon-remove {
  position: absolute;
  top: -4px;
  right: -4px;
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: #ef4444;
  color: white;
  font-size: 10px;
  line-height: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  cursor: pointer;
  padding: 0;
  opacity: 0;
  transition: opacity 0.15s;
}
.relative:hover .cat-icon-remove {
  opacity: 1;
}
.cat-color-swatch {
  width: 1.25rem;
  height: 1.25rem;
  border-radius: 50%;
  border: 2px solid var(--admin-border);
  cursor: pointer;
  flex-shrink: 0;
  transition: border-color 0.15s;
}
.cat-color-swatch:disabled {
  cursor: default;
}
.cat-color-swatch:enabled:hover {
  border-color: var(--admin-accent);
}
</style>
