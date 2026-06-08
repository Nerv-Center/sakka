<script setup lang="ts">
import { ref, computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import {
  getSpace, updateSpace, getSettings, listMediaBackends,
  listSpaces, listCategories, listPosts,
  createCategory, updateCategory, deleteCategory,
  listSpacePermissions, setSpacePermission, deleteSpacePermission,
  listUsers, getThemeAssignments, listRemixesForFile,
  listGitRemotes,
} from '@/api/client'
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
import SearchSelect from '@/components/ui/SearchSelect.vue'
import LayoutPicker from '@/components/LayoutPicker.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'
import { toErrorMessage } from '@/utils/error'

const route = useRoute()
const router = useRouter()
const slug = route.params.slug as string

const space = ref<SpaceInfo | null>(null)
const themes = ref<string[]>([])
const defaultTheme = ref('vanilla-base')
const { saving, saveStatus, error, save } = useSaveState()

const spaceName = ref('')
const spaceDescription = ref('')
const spaceTheme = ref('')
const spaceType = ref('blog')
const spaceLayout = ref('')
const spaceCover = ref('')
const spaceCoverDisplay = ref('dominant')
const spaceCoverRemixId = ref<number | null>(null)
const coverRemixes = ref<{ id: number; label: string }[]>([])
const spaceVisibility = ref('public')
const spaceDefaultVisibility = ref('')
const spaceDefaultLicense = ref('')
const spaceBackendName = ref('')
const availableBackends = ref<string[]>([])
const showCoverPicker = ref(false)
const spaceGitRemote = ref('')
const gitRemotes = ref<GitRemoteInfo[]>([])
const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  spaceName.value, spaceDescription.value, spaceType.value, spaceLayout.value, spaceCover.value, spaceCoverDisplay.value, spaceCoverRemixId.value,
  spaceVisibility.value, spaceDefaultVisibility.value, spaceDefaultLicense.value, spaceBackendName.value, spaceGitRemote.value,
])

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
const deleteLoading = ref(false)
const confirmDeleteEmpty = ref<CategoryInfo | null>(null)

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
    error.value = toErrorMessage(e, 'Failed to grant permission')
  }
}

async function handleRevokePermission(userId: number) {
  try {
    await deleteSpacePermission(slug, userId)
    permissions.value = permissions.value.filter(p => p.user_id !== userId)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to revoke permission')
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
const { openPicker, togglePicker, handlePickerChange } = useColorPicker()
const pickerPosition = ref({ top: 0, left: 0 })
const pickerCatSlug = ref<string | null>(null)

function openColorPickerAt(cat: CategoryInfo, event: MouseEvent) {
  pickerCatSlug.value = cat.slug
  const el = event.currentTarget as HTMLElement
  const rect = el.getBoundingClientRect()
  const pickerHeight = 230
  const fitsBelow = rect.bottom + pickerHeight + 8 < window.innerHeight
  pickerPosition.value = {
    top: fitsBelow ? rect.bottom + 4 : rect.top - pickerHeight - 4,
    left: rect.left,
  }
  togglePicker(cat.slug)
}

const pickerCat = computed(() => {
  if (!pickerCatSlug.value) return null
  return categories.value.find(c => c.slug === pickerCatSlug.value) ?? null
})

const { loading } = usePageLoad(async () => {
  const [spaceData, settings, cats, spaces, , backends, remotes] = await Promise.all([
    getSpace(slug),
    getSettings(),
    listCategories(slug),
    listSpaces(),
    loadPermissions(),
    listMediaBackends(),
    listGitRemotes(),
  ])
  space.value = spaceData
  spaceName.value = spaceData.name
  spaceDescription.value = spaceData.description ?? ''
  // Load theme assignment for this space
  const assigns = await getThemeAssignments()
  const spaceAssign = assigns.find(([s]: [string, string]) => s === `space.${slug}`)
  spaceTheme.value = spaceAssign ? spaceAssign[1] : ''
  spaceType.value = spaceData.space_type ?? 'blog'
  spaceLayout.value = spaceData.layout ?? ''
  spaceCover.value = spaceData.cover ?? ''
  spaceCoverDisplay.value = spaceData.cover_display ?? ''
  spaceCoverRemixId.value = spaceData.cover_remix_id ?? null
  // Load remixes for the cover image
  if (spaceCover.value) {
    try {
      const r = await listRemixesForFile(spaceCover.value)
      coverRemixes.value = r.map(rx => ({ id: rx.id, label: rx.label || 'Untitled' }))
    } catch { coverRemixes.value = [] }
  }
  spaceVisibility.value = spaceData.visibility ?? 'public'
  spaceDefaultVisibility.value = spaceData.default_visibility ?? ''
  spaceDefaultLicense.value = spaceData.default_license ?? ''
  spaceBackendName.value = spaceData.backend_name ?? ''
  spaceGitRemote.value = spaceData.git_remote ?? ''
  availableBackends.value = backends
  gitRemotes.value = remotes
  themes.value = settings.themes
  defaultTheme.value = settings.config.default_theme ?? 'vanilla-base'
  categories.value = cats
  allSpaces.value = spaces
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

const themeOptions = computed(() => [
  { name: `Site default (${defaultTheme.value})`, slug: '' },
  ...themes.value.filter(t => t !== defaultTheme.value).map(t => ({ name: t, slug: t })),
])

const backendOptions = computed(() => [
  { name: 'Site default', slug: '' },
  ...availableBackends.value.map(b => ({ name: b, slug: b })),
])

function saveSpace() {
  save(async () => {
    space.value = await updateSpace(slug, {
      name: spaceName.value,
      description: spaceDescription.value || undefined,
      // theme assignment managed on Themes page
      space_type: spaceType.value,
      layout: spaceLayout.value || undefined,
      cover: spaceCover.value || undefined,
      cover_display: spaceCover.value ? spaceCoverDisplay.value : undefined,
      cover_remix_id: spaceCoverRemixId.value ?? 0,
      visibility: spaceVisibility.value,
      default_visibility: spaceDefaultVisibility.value || undefined,
      default_license: spaceDefaultLicense.value || undefined,
      backend_name: spaceBackendName.value || undefined,
      git_remote: spaceGitRemote.value || undefined,
    })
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
    error.value = toErrorMessage(e, 'Failed to create category')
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
    error.value = toErrorMessage(e, 'Failed to rename category')
  }
}

async function updateCatField(cat: CategoryInfo, field: 'icon' | 'color', value: string) {
  error.value = ''
  try {
    const updated = await updateCategory(slug, cat.slug, { [field]: value })
    const idx = categories.value.findIndex(c => c.slug === cat.slug)
    if (idx !== -1) categories.value[idx] = updated
  } catch (e: unknown) {
    error.value = toErrorMessage(e, `Failed to update category ${field}`)
  }
}

async function startDelete(cat: CategoryInfo) {
  if (cat.post_count === 0) {
    confirmDeleteEmpty.value = cat
  } else {
    error.value = ''
    try {
      const posts = await listPosts(slug, cat.slug)
      deletingPosts.value = posts
      deletingCategory.value = cat
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Failed to load posts')
    }
  }
}

async function handleDeleteEmpty() {
  if (!confirmDeleteEmpty.value) return
  deleteLoading.value = true
  error.value = ''
  try {
    await deleteCategory(slug, confirmDeleteEmpty.value.slug)
    categories.value = categories.value.filter(
      c => c.slug !== confirmDeleteEmpty.value!.slug,
    )
    confirmDeleteEmpty.value = null
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to delete category')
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
  deleteLoading.value = true
  error.value = ''
  try {
    const result = await deleteCategory(slug, deletingCategory.value.slug, {
      selected_posts: selectedSlugs,
      target_space: targetSpace,
      target_category: targetCategory,
    })
    categories.value = categories.value.filter(
      c => c.slug !== deletingCategory.value!.slug,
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
    error.value = toErrorMessage(e, 'Failed to delete category')
  } finally {
    deleteLoading.value = false
  }
}
</script>

<template>
  <PageHeader :title="loading ? 'Loading...' : spaceName || slug">
    <template #actions>
      <button
        class="text-sm text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer flex items-center gap-1 px-2 py-1 rounded hover:bg-admin-accent-soft transition-colors"
        @click="router.push('/spaces')"
      >
        <div class="i-carbon-arrow-left text-base"></div>
        Spaces
      </button>
      <button class="btn-primary" :disabled="loading || !isDirty || saving" @click="saveSpace">
        {{ saving ? 'Saving...' : 'Save' }}
      </button>
      <span v-if="saveStatus === 'saved'" class="text-sm text-emerald-600">Saved</span>
    </template>
  </PageHeader>

  <div class="flex-1 overflow-y-auto p-8">
    <div v-if="loading" class="text-sm text-admin-muted py-12 text-center">Loading space...</div>

    <template v-else>
      <div class="max-w-xl space-y-4">
        <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">Info</h3>
          <div class="space-y-3">
            <div>
              <label class="text-xs text-admin-muted block mb-1">Name</label>
              <input
                v-model="spaceName"
                type="text"
                class="input-base"
              >
            </div>
            <div>
              <label class="text-xs text-admin-muted block mb-1">Description</label>
              <input
                v-model="spaceDescription"
                type="text"
                placeholder="Optional description"
                class="input-base"
              >
            </div>
            <div>
              <label class="text-xs text-admin-muted block mb-1">Type</label>
              <SearchSelect v-model="spaceType" :options="spaceTypeOptions" placeholder="Select type..." :clearable="false" :searchable="false" />
            </div>
          </div>
        </SectionCard>

        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">Visibility</h3>
          <div class="space-y-3">
            <div>
              <label class="text-xs text-admin-muted block mb-1">Space visibility</label>
              <select
                v-model="spaceVisibility"
                class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
              >
                <option value="public">Public — listed everywhere, visible to all</option>
                <option value="unlisted">Unlisted — accessible by URL, hidden from listings</option>
                <option value="private">Private — completely hidden from visitors</option>
              </select>
              <p v-if="spaceVisibility === 'private'" class="text-xs text-amber-600 mt-1">
                All posts in this space will be invisible to visitors.
              </p>
            </div>
            <div>
              <label class="text-xs text-admin-muted block mb-1">Default post visibility</label>
              <select
                v-model="spaceDefaultVisibility"
                class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
              >
                <option value="">Public (default)</option>
                <option value="unlisted">Unlisted</option>
              </select>
              <p class="text-xs text-admin-muted mt-1">
                New posts inherit this visibility unless overridden.
              </p>
            </div>
          </div>
        </SectionCard>

        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">License</h3>
          <div>
            <label class="text-xs text-admin-muted block mb-1">Default license for posts</label>
            <LicensePicker v-model="spaceDefaultLicense" size="small" placeholder="Site default" />
            <p class="text-xs text-admin-muted mt-1">
              Posts in this space use this license unless overridden per-post.
            </p>
          </div>
        </SectionCard>

        <SectionCard v-if="availableBackends.length > 1">
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">Media</h3>
          <div>
            <label class="text-xs text-admin-muted block mb-1">Storage backend</label>
            <SearchSelect v-model="spaceBackendName" :options="backendOptions" placeholder="Site default" :clearable="false" pinned="" />
            <p class="text-xs text-admin-muted mt-1">
              Media URLs in this space use the selected backend's public URL. Requires a site rebuild to take effect.
            </p>
          </div>
        </SectionCard>

        <SectionCard v-if="gitRemotes.length">
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">Git Remote</h3>
          <div>
            <label class="text-xs text-admin-muted block mb-1">Push content to</label>
            <select v-model="spaceGitRemote" class="input-base">
              <option value="">None (local only)</option>
              <option v-for="r in gitRemotes" :key="r.codename" :value="r.codename">
                {{ r.codename }}
              </option>
            </select>
            <p class="text-xs text-admin-muted mt-1">
              Assign this space to a named remote. Content changes are tracked in its repo.
            </p>
          </div>
        </SectionCard>

        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">Appearance</h3>
          <div class="space-y-3">
            <div>
              <label class="text-xs text-admin-muted block mb-1">Theme</label>
              <div class="flex items-center gap-2">
                <span class="text-sm">{{ spaceTheme || defaultTheme }}</span>
                <router-link :to="themeEditorUrl" class="text-xs text-admin-accent hover:text-admin-accent">Edit</router-link>
                <router-link to="/themes" class="text-xs text-admin-muted hover:text-admin-fg">Assign</router-link>
              </div>
            </div>
            <div v-if="spaceType === 'blog'">
              <label class="text-xs text-admin-muted block mb-1">Layout</label>
              <LayoutPicker v-model="spaceLayout" />
            </div>
            <div>
              <label class="text-xs text-admin-muted block mb-1">Cover Image</label>
              <div v-if="spaceCover" class="space-y-2">
                <div class="rounded-md overflow-hidden border border-admin-border bg-admin-surface">
                  <img
                    :src="`/media/${spaceCover}`"
                    :alt="spaceCover"
                    class="w-full h-32 object-cover"
                  />
                </div>
                <div class="flex items-center justify-between">
                  <span class="text-xs text-admin-muted truncate">{{ spaceCover }}</span>
                  <button
                    class="text-xs text-red-500 hover:text-red-700 bg-transparent border-none cursor-pointer p-0"
                    @click="spaceCover = ''"
                  >
                    Remove
                  </button>
                </div>
              </div>
              <button
                class="w-full text-xs px-3 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg hover:bg-admin-accent-soft cursor-pointer"
                @click="showCoverPicker = true"
              >
                {{ spaceCover ? 'Change cover' : 'Choose from media' }}
              </button>
            </div>
            <div v-if="spaceCover">
              <label class="text-xs text-admin-muted block mb-1">Card Display</label>
              <select
                v-model="spaceCoverDisplay"
                class="w-full text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
              >
                <option value="">Theme default</option>
                <option value="dominant">Dominant — large image, text below</option>
                <option value="glass">Glass — frosted overlay on image</option>
                <option value="banner">Banner — compact image band</option>
                <option value="tint">Tint — accent color overlay</option>
                <option value="cutout">Cutout — circular crop</option>
                <option value="none">None — text only</option>
              </select>
            </div>
            <div v-if="spaceCover">
              <label class="text-xs text-admin-muted block mb-1">Focal Point Remix</label>
              <div class="flex items-center gap-2">
                <select
                  v-model.number="spaceCoverRemixId"
                  class="flex-1 text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface"
                >
                  <option :value="null">None (center)</option>
                  <option v-for="r in coverRemixes" :key="r.id" :value="r.id">{{ r.label }}</option>
                </select>
                <router-link
                  :to="`/media/remix/${encodeURIComponent(spaceCover)}`"
                  class="text-xs text-admin-accent hover:text-admin-accent whitespace-nowrap"
                >Edit</router-link>
              </div>
              <p v-if="coverRemixes.length === 0" class="text-xs text-admin-muted mt-1">
                No remixes yet —
                <router-link
                  :to="`/media/remix/${encodeURIComponent(spaceCover)}`"
                  class="text-admin-accent hover:text-admin-accent"
                >create one</router-link>
              </p>
            </div>
            <div class="flex items-center gap-2 pt-1">
              <button
                class="text-sm text-admin-accent hover:text-admin-accent bg-transparent border-none cursor-pointer px-0 flex items-center gap-1"
                @click="router.push(themeEditorUrl)"
              >
                Edit theme
                <div class="i-carbon-arrow-right text-sm"></div>
              </button>
            </div>
          </div>
        </SectionCard>

        <!-- Categories -->
        <SectionCard>
          <div class="flex items-center gap-2 mb-3">
            <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider">Categories</h3>
            <div class="flex-1"></div>
            <button
              class="text-xs text-admin-accent hover:text-admin-accent bg-transparent border-none cursor-pointer flex items-center gap-0.5"
              @click="showNewCategory = !showNewCategory"
            >
              <div class="i-carbon-add text-sm"></div>
              {{ showNewCategory ? 'Cancel' : 'New' }}
            </button>
          </div>

          <!-- New category form -->
          <div v-if="showNewCategory" class="mb-3 flex items-center gap-2">
            <input
              v-model="newCategoryName"
              type="text"
              placeholder="Category name"
              class="flex-1 px-2 py-1 text-sm rounded border border-admin-border bg-admin-surface outline-none focus:border-admin-accent"
              @keydown.enter="handleCreateCategory"
              @keydown.escape="showNewCategory = false"
            >
            <button
              class="px-2.5 py-1 text-xs rounded-md bg-admin-accent text-admin-accent-fg hover:opacity-90 transition-opacity disabled:opacity-50 border-none cursor-pointer"
              :disabled="!newCategoryName.trim() || creatingCategory"
              @click="handleCreateCategory"
            >
              {{ creatingCategory ? 'Creating...' : 'Create' }}
            </button>
          </div>

          <!-- Category list -->
          <div v-if="categories.length === 0 && !showNewCategory" class="text-sm text-admin-muted py-3 text-center">
            No categories yet.
          </div>
          <div v-else class="divide-y divide-admin-border">
            <div
              v-for="cat in categories"
              :key="cat.slug"
              class="py-2 flex items-center gap-2"
            >
              <!-- Color dot -->
              <button
                class="cat-color-swatch"
                :style="{ background: cat.color || '#d1d5db' }"
                title="Category color"
                @click="openColorPickerAt(cat, $event)"
              ></button>

              <!-- Icon -->
              <div class="relative">
                <button
                  class="cat-icon-btn"
                  title="Set icon"
                  @click="openIconPicker(cat)"
                >
                  <img v-if="cat.icon" :src="'/media/' + cat.icon" alt="" class="cat-icon-preview">
                  <div v-else class="i-carbon-image text-xs text-admin-muted"></div>
                </button>
                <button
                  v-if="cat.icon"
                  class="cat-icon-remove"
                  title="Remove icon"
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
                    class="text-sm text-admin-fg hover:text-admin-accent bg-transparent border-none cursor-pointer p-0 transition-colors text-left"
                    title="Click to rename"
                    @click="startRename(cat)"
                  >
                    {{ cat.name }}
                  </button>
                  <div class="text-[10px] text-admin-muted font-mono">{{ cat.slug }}</div>
                </template>
              </div>

              <!-- Post count -->
              <span class="text-xs text-admin-muted whitespace-nowrap">
                {{ cat.post_count }} post{{ cat.post_count === 1 ? '' : 's' }}
              </span>

              <!-- Delete (hidden for "general") -->
              <button
                v-if="cat.slug !== 'general'"
                class="text-admin-muted hover:text-red-500 bg-transparent border-none cursor-pointer p-1 rounded hover:bg-red-50 transition-colors"
                title="Delete category"
                @click="startDelete(cat)"
              >
                <div class="i-carbon-trash-can text-sm"></div>
              </button>
            </div>
          </div>
        </SectionCard>

        <!-- Permissions -->
        <SectionCard>
          <h3 class="text-xs font-semibold text-admin-muted uppercase tracking-wider mb-3">Permissions</h3>
          <p class="text-xs text-admin-muted mb-3">
            Grant specific users access to this space. Admins always have full access.
          </p>

          <!-- Grant form -->
          <div class="flex gap-2 mb-3">
            <select v-model.number="newPermUserId" class="flex-1 text-sm border border-admin-border rounded-md px-2 py-1 bg-admin-surface">
              <option :value="null" disabled>Select user...</option>
              <option v-for="u in availableUsers" :key="u.id" :value="u.id">{{ u.username }}</option>
            </select>
            <select v-model="newPermRole" class="text-sm border border-admin-border rounded-md px-2 py-1 bg-admin-surface">
              <option value="editor">Editor</option>
              <option value="author">Author</option>
            </select>
            <button
              class="px-2 py-1 text-xs bg-admin-accent-soft text-admin-accent rounded-md hover:bg-admin-accent-soft border border-admin-accent"
              :disabled="!newPermUserId"
              @click="handleGrantPermission"
            >Grant</button>
          </div>

          <!-- Permission list -->
          <div v-if="permissions.length === 0" class="text-xs text-admin-muted">
            No explicit permissions. Only admins and users with matching site-level roles can access this space.
          </div>
          <div v-else class="space-y-1">
            <div
              v-for="perm in permissions"
              :key="perm.user_id"
              class="flex items-center gap-2 px-2 py-1 bg-admin-surface rounded text-sm group"
            >
              <span class="font-medium text-admin-fg">{{ usernameForId(perm.user_id) }}</span>
              <span class="text-xs text-admin-muted capitalize">{{ perm.role }}</span>
              <button
                class="ml-auto text-admin-muted hover:text-red-500 opacity-0 group-hover:opacity-100 text-xs"
                @click="handleRevokePermission(perm.user_id)"
              >Revoke</button>
            </div>
          </div>
        </SectionCard>
      </div>
    </template>
  </div>

  <!-- Empty category confirm -->
  <ConfirmModal
    v-if="confirmDeleteEmpty"
    :title="`Delete &quot;${confirmDeleteEmpty.name}&quot;`"
    message="This category is empty. It will be permanently deleted."
    confirm-label="Delete"
    :loading="deleteLoading"
    @confirm="handleDeleteEmpty"
    @close="confirmDeleteEmpty = null"
  />

  <!-- Category color picker -->
  <Teleport to="body">
    <div
      v-if="openPicker && pickerCat"
      data-color-picker
      class="fixed z-[9999]"
      :style="{ top: pickerPosition.top + 'px', left: pickerPosition.left + 'px' }"
      @mousedown.stop
    >
      <ChromePicker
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
  </Teleport>

  <!-- Delete category with post picker -->
  <DeleteCategoryModal
    v-if="deletingCategory"
    :category="deletingCategory"
    :posts="deletingPosts"
    :spaces="allSpaces"
    :current-space="slug"
    :loading="deleteLoading"
    @confirm="handleDeleteCategory"
    @close="deletingCategory = null; deletingPosts = []"
  />

  <!-- Cover image picker -->
  <MediaPickerModal
    v-if="showCoverPicker"
    @select="(url: string) => { spaceCover = url.split('/').pop()!; showCoverPicker = false }"
    @close="showCoverPicker = false"
  />

  <!-- Category icon picker -->
  <MediaPickerModal
    v-if="iconPickerCatSlug"
    @select="handleIconSelect"
    @close="iconPickerCatSlug = null"
  />
</template>

<style scoped>
.cat-icon-btn {
  width: 1.25rem;
  height: 1.25rem;
  border-radius: 4px;
  border: 1px dashed #e5e7eb;
  cursor: pointer;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  background: white;
  padding: 0;
  overflow: hidden;
  transition: border-color 0.15s;
}
.cat-icon-btn:hover {
  border-color: #6366f1;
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
  border: 2px solid #e5e7eb;
  cursor: pointer;
  flex-shrink: 0;
  transition: border-color 0.15s;
}
.cat-color-swatch:hover {
  border-color: #6366f1;
}
</style>
