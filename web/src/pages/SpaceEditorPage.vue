<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import {
  getSpace, updateSpace, getSettings,
  listSpaces, listCategories, listPosts,
  createCategory, updateCategory, deleteCategory, countCategoryDeletion,
  listSpacePermissions, setSpacePermission, deleteSpacePermission,
  listUsers, getThemeAssignments,
  listGitRemotes,
} from '@/api/client'
import type { CategoryDeletion, CategoryDeletionCount } from '@/api/generated'
import { useCategoryDeletions } from '@/composables/useCategoryDeletions'
import CategoryDeletionStatus from '@/components/CategoryDeletionStatus.vue'
import { listMediaBackends } from '@/api/media'
import type { SpaceInfo, CategoryInfo, PostInfo, PermissionEntry, UserEntry, GitRemoteInfo } from '@/api/types'
import { colorToHex } from '@/utils/css-vars'
import { useSaveState } from '@/composables/useSaveState'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useColorPicker } from '@/composables/useColorPicker'
import PageHeader from '@/components/ui/PageHeader.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import DeleteCategoryModal from '@/components/DeleteCategoryModal.vue'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import MediaImage from '@/components/ui/MediaImage.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'
import { resolveLicense } from '@/editor/resolveLicense'
import { toErrorMessage } from '@/utils/error'
import { useI18n } from 'vue-i18n'
import { useRoleLabel } from '@/composables/useRoleLabel'
import EmptyState from '@/components/ui/EmptyState.vue'
import ConfirmChoice from '@/components/ui/ConfirmChoice.vue'
import { useOperator } from '@/composables/useOperator'
import { useSpaceMadePublic } from '@/composables/useSpaceMadePublic'
import type { ConfirmRequest } from '@/composables/useSettingCommit'

const { t, locale } = useI18n()
const roleLabel = useRoleLabel()
const route = useRoute()
const router = useRouter()
const slug = route.params.slug as string

const space = ref<SpaceInfo | null>(null)
const themes = ref<string[]>([])
const defaultTheme = ref('vanilla-base')
const instanceLicense = ref('')
const { saving, saveStatus, error, save } = useSaveState()

const spaceName = ref('')
const spaceDescription = ref('')
const spaceTheme = ref('')
const spaceType = ref('blog')
// Presentation (layout, cover, card display) moved to the space Settings tab
// in the shell (kanri PresentationSection) — this console keeps infra only.
const spaceVisibility = ref('public')
const spaceDefaultVisibility = ref('')
const spaceDefaultLicense = ref('')
const spaceBackendName = ref('')
const availableBackends = ref<string[]>([])
const s3Backends = ref<string[]>([])
// The storage of an upload into a space without its own, by the space's visibility. Null when it is unavailable.
const uploadBackend = ref<string | null>(null)
const privateUploadBackend = ref<string | null>(null)
const spaceGitRemote = ref('')
const gitRemotes = ref<GitRemoteInfo[]>([])
// The theme is assigned on the Themes page.
const formSettings = () => ({
  name: spaceName.value,
  description: spaceDescription.value,
  space_type: spaceType.value,
  visibility: spaceVisibility.value,
  default_visibility: spaceDefaultVisibility.value,
  default_license: spaceDefaultLicense.value,
  backend_name: spaceBackendName.value,
  git_remote: spaceGitRemote.value,
})
let savedSettings = formSettings()
// Picking Private takes S3 out of the storage field, so that a private space
// gets S3 only when somebody picks it there afterwards. This keeps what the
// field held, while that stands.
let storageBeforePrivate: string | null = null
let storagePickedSincePrivate = false

function handleVisibilityPicked() {
  storagePickedSincePrivate = false
  if (spaceVisibility.value !== 'private') {
    if (storageBeforePrivate !== null) spaceBackendName.value = storageBeforePrivate
    storageBeforePrivate = null
    return
  }
  // The confirmation can update the visibility baseline without reloading storage.
  if (space.value?.visibility !== 'private' && s3Backends.value.includes(spaceBackendName.value)) {
    storageBeforePrivate = spaceBackendName.value
    spaceBackendName.value = s3Backends.value.includes(savedSettings.backend_name)
      ? ''
      : savedSettings.backend_name
  }
}

function handleStoragePicked() {
  storagePickedSincePrivate = true
  storageBeforePrivate = null
}

function fillForm(data: SpaceInfo) {
  space.value = data
  spaceName.value = data.name
  spaceDescription.value = data.description ?? ''
  spaceType.value = data.space_type ?? 'blog'
  spaceVisibility.value = data.visibility ?? 'public'
  spaceDefaultVisibility.value = data.default_visibility ?? ''
  spaceDefaultLicense.value = data.default_license ?? ''
  spaceBackendName.value = data.backend_name ?? ''
  spaceGitRemote.value = data.git_remote ?? ''
  storageBeforePrivate = null
  storagePickedSincePrivate = false
  savedSettings = formSettings()
}
const { isDirty, takeSnapshot, editSnapshot } = useFormSnapshot(() => Object.values(formSettings()))

// Categories
const allSpaces = ref<SpaceInfo[]>([])
const categories = ref<CategoryInfo[]>([])
const showNewCategory = ref(false)
const newCategoryName = ref('')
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

// --- Category deletes ---
const deletions = useCategoryDeletions(slug, handleDeleteFinished)
/** The category whose Stop, Resume or Keep request is on its way. */
const deletionBusy = ref<string | null>(null)
const notices = ref<{ id: number, text: string }[]>([])
/** Names by slug: a category can leave the list before its delete is seen to have finished. */
const categoryNames = new Map<string, string>()
watch(categories, list => list.forEach(c => categoryNames.set(c.slug, c.name)))

function formatCount(n: number): string {
  return new Intl.NumberFormat(locale.value).format(n)
}

function postCountLabel(cat: CategoryInfo): string {
  const deletion = deletions.forCategory(cat.slug)
  const n = deletion ? deletion.remaining : cat.post_count
  return t('pages.spaceEditorPage.postCount', { n: formatCount(n) }, n)
}

// A deletion can finish and refresh the list while the page is still loading.
let categoryRequest = 0
async function loadCategories() {
  const request = ++categoryRequest
  const list = await listCategories(slug)
  if (request === categoryRequest) categories.value = list
}

async function reloadCategories() {
  try {
    await loadCategories()
  } catch (e: unknown) {
    error.value = toErrorMessage(e)
  }
}

function handleDeleteFinished(d: CategoryDeletion) {
  const name = categories.value.find(c => c.slug === d.category)?.name ?? categoryNames.get(d.category) ?? d.category
  const parts = [t('categoryDeletion.deleted', { name })]
  if (d.moved_to_target > 0) {
    parts.push(t('categoryDeletion.movedToTarget', {
      n: formatCount(d.moved_to_target),
      category: d.target_category_name ?? d.target_category,
      space: d.target_space_name ?? d.target_space,
    }, d.moved_to_target))
  }
  if (d.moved_to_general > 0) {
    parts.push(t('categoryDeletion.movedToGeneral', { n: formatCount(d.moved_to_general) }, d.moved_to_general))
  }
  notices.value.push({ id: d.id, text: parts.join(' ') })
  categories.value = categories.value.filter(c => c.slug !== d.category)
  void reloadCategories()
}

async function handleDeletionAction(action: 'stop' | 'resume' | 'keep', category: string) {
  deletionBusy.value = category
  error.value = ''
  try {
    await deletions[action](category)
    if (action === 'keep') await reloadCategories()
  } catch (e: unknown) {
    error.value = toErrorMessage(e)
    // The delete may have changed elsewhere; show its current state.
    await deletions.load().catch(() => {})
  } finally {
    deletionBusy.value = null
  }
}

// --- Permissions ---
const permissions = ref<PermissionEntry[]>([])
const allUsers = ref<UserEntry[]>([])
const newPermUserId = ref<number | null>(null)
const newPermRole = ref('editor')

async function loadPermissions() {
  try {
    const [perms, users] = await Promise.all([
      listSpacePermissions(slug),
      listUsers(),
    ])
    permissions.value = perms
    allUsers.value = users
  } catch { /* non-critical */ }
}

const availableUsers = computed(() =>
  allUsers.value.filter(u => !permissions.value.some(p => p.user_id === u.id))
)

async function handleGrantPermission() {
  if (!newPermUserId.value) return
  try {
    const entry = await setSpacePermission(slug, newPermUserId.value, newPermRole.value)
    permissions.value.push(entry)
    newPermUserId.value = null
    newPermRole.value = 'editor'
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not grant permission. Try again.')
  }
}

async function handleRevokePermission(userId: number) {
  try {
    await deleteSpacePermission(slug, userId)
    permissions.value = permissions.value.filter(p => p.user_id !== userId)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not revoke permission. Try again.')
  }
}

function usernameForId(id: number): string {
  return allUsers.value.find(u => u.id === id)?.username ?? `User #${id}`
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
  if (!catSlug) return
  const cat = categories.value.find(c => c.slug === catSlug)
  if (cat) {
    cat.icon = filename
    updateCatField(cat, 'icon', filename)
  }
}

function clearIcon(cat: CategoryInfo) {
  cat.icon = null
  updateCatField(cat, 'icon', '')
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

// Only operators may read the git remotes. For everybody else the page has no
// git section.
const { isOperator, refreshOperator } = useOperator()
async function loadGitRemotes(): Promise<GitRemoteInfo[]> {
  await refreshOperator()
  return isOperator.value ? listGitRemotes() : []
}

const { loading } = usePageLoad(async () => {
  const [spaceData, settings, spaces, backends, remotes] = await Promise.all([
    getSpace(slug),
    getSettings(),
    listSpaces(),
    listMediaBackends(),
    loadGitRemotes(),
    loadPermissions(),
    loadCategories(),
    deletions.load(),
  ])
  // Load theme assignment for this space
  const assigns = await getThemeAssignments()
  const spaceAssign = assigns.find(([s]: [string, string]) => s === `space.${slug}`)
  spaceTheme.value = spaceAssign ? spaceAssign[1] : ''
  availableBackends.value = backends.backends
  s3Backends.value = backends.s3_backends
  uploadBackend.value = backends.upload_backend
  privateUploadBackend.value = backends.private_upload_backend
  gitRemotes.value = remotes
  themes.value = settings.themes
  defaultTheme.value = settings.config.default_theme ?? 'vanilla-base'
  instanceLicense.value = resolveLicense(null, undefined, settings.config).name
  allSpaces.value = spaces
  fillForm(spaceData)
  takeSnapshot()
}, error)

const spaceTypeOptions = [
  { name: 'Blog', slug: 'blog' },
  { name: 'Wiki', slug: 'wiki' },
  { name: 'Notes', slug: 'notes' },
]

const themeEditorUrl = computed(() => {
  const theme = spaceTheme.value || defaultTheme.value
  return `/themes/${theme}`
})

function storageLabel(name: string): string {
  return s3Backends.value.includes(name) ? t('settings.mediaSettings.migration.s3Name', { name }) : name
}
const defaultStorageLabel = computed(() => {
  const name = spaceVisibility.value === 'private' ? privateUploadBackend.value : uploadBackend.value
  return name === null
    ? t('pages.spaceEditorPage.backendOptionSiteDefaultUnnamed')
    : t('pages.spaceEditorPage.backendOptionSiteDefault', { value: storageLabel(name) })
})
const backendOptions = computed(() => [
  { name: defaultStorageLabel.value, slug: '' },
  ...availableBackends.value.map(b => ({ name: storageLabel(b), slug: b })),
])

const spaceMadePublic = useSpaceMadePublic()
/** What a save that takes the space out of private asks first. */
const publicQuestion = ref<ConfirmRequest | null>(null)
const makeFilesPublic = ref(false)
/** Says how many files stayed private when the space was made public with them. */
const filesLeft = ref('')

async function handleSave() {
  filesLeft.value = ''
  if (spaceVisibility.value !== savedSettings.visibility && spaceVisibility.value !== 'private') {
    saving.value = true
    error.value = ''
    try {
      publicQuestion.value = await spaceMadePublic.question(slug, spaceVisibility.value)
    } catch (e: unknown) {
      error.value = toErrorMessage(e)
      return
    } finally {
      saving.value = false
    }
    makeFilesPublic.value = false
    if (publicQuestion.value) {
      takeOverPrivate()
      return
    }
  }
  await saveSpace()
}

/** The question found the space private, also when it was not yet as the page
 *  loaded. Every other visibility is a change from here on. */
function takeOverPrivate() {
  savedSettings.visibility = 'private'
  const field = Object.keys(savedSettings).indexOf('visibility')
  editSnapshot((value, index) => index === field ? 'private' : value)
}

async function handleConfirmPublic() {
  publicQuestion.value = null
  await saveSpace(makeFilesPublic.value)
}

function saveSpace(withFiles = false) {
  return save(async () => {
    // Presentation fields (layout, cover, card display) are intentionally
    // absent — they are edited in the space Settings tab and an infra save
    // here must not clobber them. A setting is sent only when it was changed
    // here, so that a change made elsewhere stays. An empty text clears it.
    const settings = formSettings()
    const changed = new Set((Object.keys(settings) as (keyof typeof settings)[])
      .filter(key => settings[key] !== savedSettings[key]))
    // The server takes a remote storage off a space made private and logs it,
    // unless the save names one. So a storage picked here is named, also when
    // it is the saved one, and the removal of S3 is left to the server.
    if (settings.visibility === 'private' && space.value?.visibility !== 'private') {
      if (storagePickedSincePrivate) changed.add('backend_name')
      else if (storageBeforePrivate !== null) changed.delete('backend_name')
    }
    const data = Object.fromEntries([...changed].map(key => [key, settings[key]]))
    const saved = await (withFiles ? updateSpace(slug, data, { makeFilesPublic: true }) : updateSpace(slug, data))
    filesLeft.value = spaceMadePublic.filesLeft(saved.private_files)
    fillForm(saved)
    takeSnapshot()
  })
}

// --- Category CRUD ---

async function handleCreateCategory() {
  if (!newCategoryName.value.trim()) return
  creatingCategory.value = true
  error.value = ''
  try {
    const cat = await createCategory(slug, { name: newCategoryName.value.trim() })
    categories.value.push(cat)
    newCategoryName.value = ''
    showNewCategory.value = false
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not create category. Try again.')
  } finally {
    creatingCategory.value = false
  }
}

function startRename(cat: CategoryInfo) {
  editingCategory.value = cat.slug
  editName.value = cat.name
}

async function finishRename(cat: CategoryInfo) {
  const trimmed = editName.value.trim()
  editingCategory.value = null
  if (!trimmed || trimmed === cat.name) return

  error.value = ''
  try {
    const updated = await updateCategory(slug, cat.slug, { name: trimmed })
    const idx = categories.value.findIndex(c => c.slug === cat.slug)
    if (idx !== -1) categories.value[idx] = updated
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Could not rename category. Try again.')
  }
}

async function updateCatField(cat: CategoryInfo, field: 'icon' | 'color', value: string) {
  error.value = ''
  try {
    const updated = await updateCategory(slug, cat.slug, { [field]: value })
    const idx = categories.value.findIndex(c => c.slug === cat.slug)
    if (idx !== -1) categories.value[idx] = updated
  } catch (e: unknown) {
    error.value = toErrorMessage(e, `Could not update category ${field}. Try again.`)
  }
}

async function startDelete(cat: CategoryInfo) {
  deleteError.value = ''
  error.value = ''
  try {
    // The category's post count leaves out drafts, so it cannot tell an empty category.
    const [count, posts] = await Promise.all([countCategoryDeletion(slug, cat.slug), listPosts(slug, cat.slug)])
    if (count.posts + count.drafts === 0) {
      confirmDeleteEmpty.value = cat
      return
    }
    deletingCount.value = count
    deletingPosts.value = posts
    deletingCategory.value = cat
  } catch (e: unknown) {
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
      categories.value = categories.value.filter(
        c => c.slug !== category,
      )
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
    categories.value = categories.value.filter(
      c => c.slug !== category,
    )
    // Update general's count
    const general = categories.value.find(c => c.slug === 'general')
    if (general) {
      general.post_count += result.moved_to_general
    }
    // Update target's count (if in same space)
    if (targetCategory && (!targetSpace || targetSpace === slug)) {
      const target = categories.value.find(c => c.slug === targetCategory)
      if (target) {
        target.post_count += result.moved_to_target
      }
    }
    deletingCategory.value = null
    deletingPosts.value = []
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
  <PageHeader :title="loading ? t('pages.spaceEditorPage.loading') : spaceName || slug">
    <template #actions>
      <button
        class="text-sm text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer flex items-center gap-1 px-2 py-1 rounded hover:bg-admin-accent-soft transition-colors"
        @click="router.push('/spaces')"
      >
        <div class="i-carbon-arrow-left text-base"></div>
        {{ t('pages.spaceEditorPage.backToSpaces') }}
      </button>
      <button class="btn-primary" :disabled="loading || !isDirty || saving" @click="handleSave">
        {{ saving ? t('pages.spaceEditorPage.saving') : t('pages.spaceEditorPage.save') }}
      </button>
      <span v-if="saveStatus === 'saved'" class="text-sm text-admin-success-text">{{ t('pages.spaceEditorPage.saved') }}</span>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <div v-if="loading" class="text-sm text-admin-muted py-12 text-center">{{ t('pages.spaceEditorPage.loadingSpace') }}</div>

    <ErrorBanner v-else-if="!space" class="max-w-xl" :message="error" :dismissible="false" />
    <template v-else>
      <div class="max-w-xl space-y-4">
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
        <ErrorBanner v-if="filesLeft" tone="warning" :message="filesLeft" @dismiss="filesLeft = ''" />

        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('pages.spaceEditorPage.sectionInfo') }}</h3>
          <div class="space-y-3">
            <div>
              <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelName') }}</label>
              <input
                v-model="spaceName"
                type="text"
                class="input-base"
              >
            </div>
            <div>
              <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelDescription') }}</label>
              <input
                v-model="spaceDescription"
                type="text"
                :placeholder="t('pages.spaceEditorPage.placeholderDescription')"
                class="input-base"
              >
            </div>
            <div>
              <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelType') }}</label>
              <SearchSelect v-model="spaceType" :options="spaceTypeOptions" :placeholder="t('pages.spaceEditorPage.placeholderSelectType')" :clearable="false" :searchable="false" />
            </div>
          </div>
        </SectionCard>

        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('pages.spaceEditorPage.sectionVisibility') }}</h3>
          <div class="space-y-3">
            <div>
              <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelSpaceVisibility') }}</label>
              <select
                v-model="spaceVisibility"
                :disabled="saving"
                @change="handleVisibilityPicked"
                class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
              >
                <option value="public">{{ t('pages.spaceEditorPage.visibilityPublic') }}</option>
                <option value="unlisted">{{ t('pages.spaceEditorPage.visibilityUnlisted') }}</option>
                <option value="private">{{ t('pages.spaceEditorPage.visibilityPrivate') }}</option>
              </select>
              <p v-if="spaceVisibility === 'private'" class="text-xs text-admin-warning-text mt-1">
                {{ t('pages.spaceEditorPage.privateWarning') }}
              </p>
            </div>
            <div>
              <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelDefaultPostVisibility') }}</label>
              <select
                v-model="spaceDefaultVisibility"
                class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
              >
                <option value="">{{ t('pages.spaceEditorPage.defaultVisibilityPublic') }}</option>
                <option value="unlisted">{{ t('pages.spaceEditorPage.defaultVisibilityUnlisted') }}</option>
              </select>
            </div>
          </div>
        </SectionCard>

        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('pages.spaceEditorPage.sectionLicense') }}</h3>
          <div>
            <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelDefaultLicense') }}</label>
            <LicensePicker v-model="spaceDefaultLicense" size="small" :placeholder="t('pages.spaceEditorPage.placeholderSiteDefault', { value: instanceLicense })" />
          </div>
        </SectionCard>

        <SectionCard v-if="availableBackends.length > 1">
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('pages.spaceEditorPage.sectionMedia') }}</h3>
          <div>
            <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelStorageBackend') }}</label>
            <SearchSelect v-model="spaceBackendName" @update:model-value="handleStoragePicked" :options="backendOptions" :placeholder="defaultStorageLabel" :clearable="false" pinned="" />
            <p v-if="spaceVisibility === 'private' && s3Backends.includes(spaceBackendName)" class="text-xs text-admin-warning-text mt-1">
              {{ t('pages.spaceEditorPage.privateToS3Warning') }}
            </p>
          </div>
        </SectionCard>

        <SectionCard v-if="gitRemotes.length">
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('pages.spaceEditorPage.sectionGitRemote') }}</h3>
          <div>
            <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelPushContentTo') }}</label>
            <select v-model="spaceGitRemote" class="input-base">
              <option value="">{{ t('pages.spaceEditorPage.gitRemoteNone') }}</option>
              <option v-for="r in gitRemotes" :key="r.codename" :value="r.codename">
                {{ r.codename }}
              </option>
            </select>
          </div>
        </SectionCard>

        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('pages.spaceEditorPage.sectionAppearance') }}</h3>
          <div class="space-y-3">
            <div>
              <label class="text-xs text-admin-muted block mb-1">{{ t('pages.spaceEditorPage.labelTheme') }}</label>
              <div class="flex items-center gap-2">
                <span class="text-sm">{{ spaceTheme || defaultTheme }}</span>
                <router-link :to="themeEditorUrl" class="text-xs text-admin-accent hover:text-admin-accent">{{ t('pages.spaceEditorPage.edit') }}</router-link>
                <router-link to="/themes" class="text-xs text-admin-muted hover:text-admin-fg">{{ t('pages.spaceEditorPage.assign') }}</router-link>
              </div>
            </div>
            <p class="text-xs text-admin-muted">
              <router-link :to="`/s/${slug}/settings`" class="text-admin-accent hover:text-admin-accent">{{ t('pages.spaceEditorPage.settingsTab') }}</router-link>
            </p>
            <div class="flex items-center gap-2 pt-1">
              <button
                class="text-sm text-admin-accent hover:text-admin-accent bg-transparent border-none cursor-pointer px-0 flex items-center gap-1"
                @click="router.push(themeEditorUrl)"
              >
                {{ t('pages.spaceEditorPage.editTheme') }}
                <div class="i-carbon-arrow-right text-sm"></div>
              </button>
            </div>
          </div>
        </SectionCard>

        <!-- Categories -->
        <SectionCard>
          <div class="flex items-center gap-2 mb-3">
            <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider">{{ t('pages.spaceEditorPage.sectionCategories') }}</h3>
            <div class="flex-1"></div>
            <button
              class="text-xs text-admin-accent hover:text-admin-accent bg-transparent border-none cursor-pointer flex items-center gap-0.5"
              @click="showNewCategory = !showNewCategory"
            >
              <div class="i-carbon-add text-sm"></div>
              {{ showNewCategory ? t('pages.spaceEditorPage.cancel') : t('pages.spaceEditorPage.new') }}
            </button>
          </div>

          <!-- New category form -->
          <div v-if="showNewCategory" class="mb-3 flex items-center gap-2">
            <input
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
                  @click="clearIcon(cat)"
                >&times;</button>
              </div>

              <!-- Name (editable) -->
              <div class="flex-1 min-w-0">
                <template v-if="editingCategory === cat.slug">
                  <input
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
        </SectionCard>

        <!-- Permissions -->
        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">{{ t('pages.spaceEditorPage.sectionPermissions') }}</h3>
          <!-- Grant form -->
          <div class="flex gap-2 mb-3">
            <select v-model.number="newPermUserId" class="flex-1 text-sm border border-admin-border rounded-md px-2 py-1 bg-admin-surface">
              <option :value="null" disabled>{{ t('pages.spaceEditorPage.selectUser') }}</option>
              <option v-for="u in availableUsers" :key="u.id" :value="u.id">{{ u.username }}</option>
            </select>
            <select v-model="newPermRole" class="text-sm border border-admin-border rounded-md px-2 py-1 bg-admin-surface">
              <option value="editor">{{ t('pages.spaceEditorPage.roleEditor') }}</option>
              <option value="author">{{ t('pages.spaceEditorPage.roleAuthor') }}</option>
            </select>
            <button
              class="px-2 py-1 text-xs bg-admin-accent-soft text-admin-accent-text rounded-md hover:bg-admin-accent-soft border border-admin-accent"
              :disabled="!newPermUserId"
              @click="handleGrantPermission"
            >{{ t('pages.spaceEditorPage.grant') }}</button>
          </div>

          <!-- Permission list -->
          <EmptyState v-if="permissions.length === 0" compact>{{ t('pages.spaceEditorPage.noPermissions') }}</EmptyState>
          <div v-else class="space-y-1">
            <div
              v-for="perm in permissions"
              :key="perm.user_id"
              class="flex items-center gap-2 px-2 py-1 bg-admin-surface rounded text-sm group"
            >
              <span class="font-medium text-admin-fg">{{ usernameForId(perm.user_id) }}</span>
              <span class="text-xs text-admin-muted">{{ roleLabel(perm.role) }}</span>
              <button
                class="ml-auto text-admin-muted hover:text-admin-danger-text opacity-0 group-hover:opacity-100 text-xs"
                @click="handleRevokePermission(perm.user_id)"
              >{{ t('pages.spaceEditorPage.revoke') }}</button>
            </div>
          </div>
        </SectionCard>
      </div>
    </template>
  </div>

  <ConfirmModal
    v-if="publicQuestion"
    :title="publicQuestion.title"
    :details="publicQuestion.details"
    :confirm-label="publicQuestion.confirmLabel"
    variant="primary"
    @confirm="handleConfirmPublic"
    @cancel="publicQuestion = null"
  >
    <template v-if="publicQuestion.choice" #content>
      <ConfirmChoice v-model="makeFilesPublic" v-bind="publicQuestion.choice" />
    </template>
  </ConfirmModal>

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
      @update:model-value="handlePickerChange(pickerCat!.slug, $event, (slug, hex) => {
        const cat = categories.find(c => c.slug === slug)
        if (cat) {
          cat.color = hex
          updateCatField(cat, 'color', hex)
        }
      })"
    />
  </div>

  <!-- Delete category with post picker -->
  <DeleteCategoryModal
    v-if="deletingCategory"
    :category="deletingCategory"
    :posts="deletingPosts"
    :count="deletingCount"
    :spaces="allSpaces"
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
